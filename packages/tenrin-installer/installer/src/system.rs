//! Puts the system on the disk that the disk step prepared.
//!
//! pacman is run directly, with --root, rather than through pacstrap. pacstrap
//! mounts the live system's own /run in the new one, so hooks there see a
//! running systemd and the live system's services; it also leaves pacman on the
//! live system's hooks folder, missing the new system's, and cleans up by
//! itself, apart from our list. Here each mount is on that one list, the new
//! system has an empty /run of its own, and the firmware's boot list is never
//! mounted, so nothing installed can reach it.
use crate::{
    candidate, choose, command, files, finish, finish_telling,
    journal::{Journal, Outcome, Phase},
    machine::{self, Discovered, Executed, InstallAnswers, MachineBackend, Plan},
    mapped, mounted, open, packages,
    progress::{Counter, Tell},
    run, secure_boot_off,
    settings::{check_unused, Secret},
    step, Choices, Disk, Folders, Identity, Installed, Job, Made, Open, Progress, Settings, Stage,
    Target,
};
use anyhow::{ensure, Context, Result};
use files::Ids;
use std::{
    fs::{self, OpenOptions, Permissions},
    io::Write,
    os::fd::AsRawFd,
    os::unix::fs::{symlink, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
};

/// Switched on in the new system. systemctl refuses a name that isn't there.
pub(crate) const SERVICES: [&str; 8] = [
    "NetworkManager.service",
    "bluetooth.service",
    "systemd-timesyncd.service",
    "power-profiles-daemon.service",
    // Printing starts when something prints.
    "cups.socket",
    "nftables.service",
    "snapper-cleanup.timer",
    "limine-snapper-sync.service",
];

/// The VM rehearsal's way in: erases its blank disk and puts Tenrin on it. Runs
/// only in Tenrin's test VM. Caller owns and clears the password, and calls
/// `no_crash_dumps` before filling it. Everything that can be checked is checked
/// before the disk is touched. Returns the IDs of the start-up and the encrypted
/// partition.
pub fn install(
    d: &Disk,
    boot: &str,
    confirmation: &str,
    password: &[u8],
    settings: &Settings,
    folders: &Folders,
) -> Result<Installed> {
    let disk = d
        .identity()
        .context("The rehearsal disk has no valid identity")?;
    let answers = InstallAnswers {
        settings: settings.clone(),
        disk,
        confirmation: confirmation.to_owned(),
        password: Secret::from_bytes(password),
        folders: folders.clone(),
    };
    let mut backend = RealBackend {
        mode: Mode::Rehearsal {
            boot: boot.to_owned(),
        },
        tell: &|_| (),
    };
    let mut journal = Journal::null();
    machine::run(&mut backend, answers, &mut journal)
}

/// The same on the disk the person chose, whatever is on it now. `identity` is
/// everything they were shown of it; the disk is looked up again from that.
/// Tells each stage as it starts: until `Stage::Erase`, nothing is written.
pub fn install_chosen(
    identity: &Identity,
    confirmation: &str,
    password: &[u8],
    settings: &Settings,
    folders: &Folders,
    tell: Tell,
) -> Result<Installed> {
    let mut journal = Journal::null();
    install_chosen_with_journal(
        identity,
        confirmation,
        password,
        settings,
        folders,
        tell,
        &mut journal,
    )
}

#[cfg_attr(feature = "rehearsal-hooks", allow(dead_code))]
pub(crate) fn install_chosen_with_journal(
    identity: &Identity,
    confirmation: &str,
    password: &[u8],
    settings: &Settings,
    folders: &Folders,
    tell: Tell,
    journal: &mut Journal,
) -> Result<Installed> {
    tell(Progress::at(Stage::Check));
    let answers = InstallAnswers {
        settings: settings.clone(),
        disk: identity.clone(),
        confirmation: confirmation.to_owned(),
        password: Secret::from_bytes(password),
        folders: folders.clone(),
    };
    let mut backend = RealBackend {
        mode: Mode::Chosen,
        tell,
    };
    machine::run(&mut backend, answers, journal)
}

enum Mode {
    Chosen,
    Rehearsal { boot: String },
}

struct RealBackend<'a> {
    mode: Mode,
    tell: Tell<'a>,
}

impl MachineBackend for RealBackend<'_> {
    fn discover(&mut self) -> Result<Discovered> {
        let secure_boot_error = secure_boot_off().err().map(|e| format!("{e:#}"));
        let choices = match &self.mode {
            Mode::Chosen => {
                run("udevadm", &["settle", "--timeout=15"], None)?;
                choose::choices()?
            }
            Mode::Rehearsal { boot } => Choices {
                offered: vec![candidate(boot)?],
                refused: Vec::new(),
                start_known: true,
            },
        };
        let needs_nvidia = packages::needs_nvidia(Path::new("/sys/bus/pci/devices"))?;
        Ok(Discovered {
            secure_boot_error,
            choices,
            needs_nvidia,
        })
    }

    fn check_locale_exists(&self, settings: &Settings) -> Result<()> {
        settings.check_locale_exists(Path::new("/usr/share/i18n/locales"))
    }

    fn check_packages(&self, folders: &Folders, names: &[&str]) -> Result<()> {
        folders.check(names)
    }

    fn execute(&mut self, plan: &Plan, password: &[u8], journal: &mut Journal) -> Result<Executed> {
        // Files made here and by every tool get their ordinary permissions,
        // however the installer was started.
        unsafe { libc::umask(0o022) };
        let target = match &self.mode {
            Mode::Chosen => Target::Chosen(&plan.identity),
            Mode::Rehearsal { boot } => Target::Rehearsal { boot },
        };
        let job = Job {
            disk: &plan.disk,
            target,
            confirmation: "erase",
            key: password,
            tell: self.tell,
            esp: plan.esp_uuid,
            root: plan.root_uuid,
            slots: plan.slots.clone(),
        };
        let what = What {
            password,
            plan,
            tell: self.tell,
        };
        let installed = step(job, &mut |_| Ok(()), journal, |disk, made, journal| {
            build(disk, made, &what, journal)
        })?;
        Ok(Executed {
            esp: installed.esp,
            root: installed.root,
            recovery_key: installed.recovery_key,
            startup_checked: true,
            sign_in_checked: true,
            flushed: true,
        })
    }

    fn verify(
        &mut self,
        plan: &Plan,
        executed: Executed,
        journal: &mut Journal,
    ) -> Result<Installed> {
        let map = format!("tenrin-{}", executed.root);
        let raw_mount = format!("/run/{map}");
        let sys_mount = format!("/run/{map}-system");
        ensure!(
            !mapped(&map)? && !mounted(&raw_mount)? && !mounted(&sys_mount)?,
            "Installer mapping or mount remained open after clean-up"
        );
        journal.step(
            Phase::Verify,
            "verify-cleanup",
            Outcome::Ok,
            Some(&plan.identity),
            None,
        );
        Ok(Installed {
            esp: executed.esp,
            root: executed.root,
            recovery_key: executed.recovery_key,
        })
    }
}

/// What goes on the disk.
struct What<'a> {
    password: &'a [u8],
    plan: &'a Plan,
    tell: Tell<'a>,
}

fn build(disk: Open, made: &mut Vec<Made>, what: &What, journal: &mut Journal) -> Result<()> {
    let plan = what.plan;
    let settings = &plan.settings;
    let disk_id = Some(&plan.identity);
    let tell = |stage| (what.tell)(Progress::at(stage));
    let volume = format!("/dev/mapper/{}", disk.map);
    let ids = Ids {
        luks: id(&disk.root.path)?,
        system: id(&volume)?,
        esp: id(&disk.esp.path)?,
        // Never the live system's: start-up entries are named by it, and no two
        // computers may share one.
        machine: plan.machine_id.clone(),
    };
    let new = System {
        root: format!("/run/{}-system", disk.map),
    };
    journal.step(Phase::Execute, "mount", Outcome::Started, disk_id, None);
    new.mount(disk, &volume, made)
        .context("Could not open the new system's folders")?;
    journal.step(Phase::Execute, "mount", Outcome::Ok, disk_id, None);
    // Opened before anything is written, so that they hear of every write that
    // fails. Closed again on the way out, before clean-up.
    let written = [new.path(""), new.path("boot")].map(fs::File::open);
    new.write_before(&ids, settings)
        .context("Could not write the first settings")?;
    tell(Stage::Packages);
    journal.step(Phase::Execute, "packages", Outcome::Started, disk_id, None);
    new.install(&plan.folders, &plan.packages, what.tell)
        .context("Could not install the packages")?;
    journal.step(Phase::Execute, "packages", Outcome::Ok, disk_id, None);
    tell(Stage::Settings);
    journal.step(
        Phase::Execute,
        "check-startup",
        Outcome::Started,
        disk_id,
        None,
    );
    new.check_start_up(&ids)
        .context("The new disk would not start")?;
    journal.step(Phase::Execute, "check-startup", Outcome::Ok, disk_id, None);
    new.write_after(&ids, settings)
        .context("Could not write the settings")?;
    new.set_up_pacman(&plan.folders)
        .context("Could not set up software updates")?;
    tell(Stage::Account);
    journal.step(
        Phase::Execute,
        "add-person",
        Outcome::Started,
        disk_id,
        None,
    );
    new.add_person(what.password, settings)
        .context("Could not add your account")?;
    journal.step(Phase::Execute, "add-person", Outcome::Ok, disk_id, None);
    tell(Stage::Finish);
    new.set_up_sign_in(settings)?;
    new.switch_on_services(&plan.services)
        .context("Could not switch on the services")?;
    for folder in written {
        finish_writing(&folder?).context("Could not finish writing to the disk")?;
    }
    journal.step(Phase::Execute, "syncfs", Outcome::Ok, disk_id, None);
    Ok(())
}

/// Unlike the sync command, this hears of writes that failed. A file system
/// that had to give up makes itself read-only.
fn finish_writing(folder: &fs::File) -> Result<()> {
    let fd = folder.as_raw_fd();
    if unsafe { libc::syncfs(fd) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let mut about = unsafe { std::mem::zeroed::<libc::statvfs>() };
    if unsafe { libc::fstatvfs(fd, &mut about) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    ensure!(
        about.f_flag & libc::ST_RDONLY == 0,
        "The disk had an error and stopped taking writes"
    );
    Ok(())
}

/// Asks the disk itself, as udev's records can be behind.
fn id(path: &str) -> Result<String> {
    let args = ["--probe", "--match-tag", "UUID", "--output", "value", path];
    let id = output(command("blkid", &args), "blkid")?.trim().to_owned();
    ensure!(!id.is_empty(), "{path} has no ID");
    Ok(id)
}

fn output(mut c: Command, tool: &str) -> Result<String> {
    let out = c
        .stderr(std::process::Stdio::inherit())
        .output()
        .with_context(|| format!("Could not start {tool}"))?;
    ensure!(out.status.success(), "{tool} failed");
    Ok(String::from_utf8(out.stdout)?)
}

/// Programs run on the new system get a process list of their own, so anything
/// they leave running (gpg's helper does) ends with them and can't keep the
/// disk busy. They are told not to look for a running systemd.
fn apart(args: &[&str]) -> Command {
    let mut c = command("unshare", &["--fork", "--pid", "--kill-child"]);
    c.args(args)
        .env("LC_ALL", "C.UTF-8")
        .env("SYSTEMD_OFFLINE", "1");
    c
}

/// The new system, mounted.
struct System {
    root: String,
}

impl System {
    fn path(&self, inside: &str) -> PathBuf {
        Path::new(&self.root).join(inside)
    }

    /// Writes a file, whole, with exactly these permissions. A link is never
    /// followed: one the packages made could lead into the live system.
    fn write(&self, name: &str, text: &str, mode: u32) -> Result<()> {
        let path = self.path(name);
        (|| -> Result<()> {
            fs::create_dir_all(path.parent().context("No folder")?)?;
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&path)?;
            file.write_all(text.as_bytes())?;
            file.set_permissions(Permissions::from_mode(mode))?;
            Ok(())
        })()
        .with_context(|| format!("Could not write /{name}"))
    }

    fn add_to(&self, name: &str, text: &str) -> Result<()> {
        let all = fs::read_to_string(self.path(name))? + text;
        self.write(name, &all, 0o644)
    }

    /// Runs a program of the new system, inside it.
    fn run(&self, args: &[&str], input: Option<&[u8]>) -> Result<()> {
        finish(self.inside(args), args[0], input)
    }
    fn ask(&self, args: &[&str]) -> Result<String> {
        output(self.inside(args), args[0])
    }
    fn inside(&self, args: &[&str]) -> Command {
        let mut c = apart(&["/usr/bin/chroot", &self.root]);
        c.args(args);
        c
    }

    fn mount(&self, disk: Open, volume: &str, made: &mut Vec<Made>) -> Result<()> {
        // Btrfs takes settings such as compression from a disk's first mount, so
        // the disk step's plain one ends here. Clean-up passes over it.
        run("umount", &[&format!("/run/{}", disk.map)], None)?;
        // Noted only once made: a folder that was already there is not ours.
        fs::create_dir(&self.root)?;
        made.push(Made::Folder(self.root.clone()));
        let mut mount = |inside: &str, args: &[&str]| -> Result<()> {
            let dir = format!("{}{inside}", self.root);
            let dir = dir.trim_end_matches('/');
            if inside != "/" {
                fs::create_dir_all(dir)?;
            }
            // Noted before it is tried, as in the disk step.
            made.push(Made::Mount(dir.to_owned()));
            run("mount", &[args, &[dir]].concat(), None)
                .with_context(|| format!("Could not open {inside}"))
        };
        for (name, place) in files::SUBVOLUMES {
            let options = files::subvolume_options(name);
            mount(place, &["-t", "btrfs", "-o", &options, volume])?;
        }
        ensure!(mapped(disk.map)?, "The encrypted volume has gone");
        // Mounting claims the partition itself, so ours has to go first. The
        // name must still lead to the same one.
        drop(disk.esp_claim.take());
        open(&disk.esp.path, &disk.esp.device, false, 0)?;
        let esp = &disk.esp.path;
        mount("/boot", &["-t", "vfat", "-o", files::ESP_OPTIONS, esp])?;

        // What programs expect to find. /sys is read-only and without the
        // firmware's settings (efivarfs).
        let safe = "nosuid,nodev,noexec";
        mount("/proc", &["-t", "proc", "-o", safe, "proc"])?;
        mount("/sys", &["-t", "sysfs", "-o", &format!("ro,{safe}"), "sys"])?;
        mount("/dev", &["-t", "devtmpfs", "-o", "mode=0755,nosuid", "dev"])?;
        let terminals = "mode=0620,gid=5,nosuid,noexec";
        mount("/dev/pts", &["-t", "devpts", "-o", terminals, "devpts"])?;
        let shared = "mode=1777,nosuid,nodev";
        mount("/dev/shm", &["-t", "tmpfs", "-o", shared, "shm"])?;
        mount(
            "/run",
            &["-t", "tmpfs", "-o", "mode=0755,nosuid,nodev", "run"],
        )?;
        mount("/tmp", &["-t", "tmpfs", "-o", shared, "tmp"])
    }

    /// What the packages' hooks read as they go in. None of these files belongs
    /// to a package, or pacman would refuse to install over it.
    fn write_before(&self, ids: &Ids, settings: &Settings) -> Result<()> {
        let console = settings.console_layout()?;
        self.write("etc/machine-id", &format!("{}\n", ids.machine), 0o444)?;
        self.write("etc/default/limine", &files::limine_settings(ids), 0o644)?;
        self.write(
            "etc/vconsole.conf",
            &files::vconsole(console, settings),
            0o644,
        )?;
        self.write(
            "etc/mkinitcpio.conf.d/tenrin.conf",
            files::MKINITCPIO,
            0o644,
        )?;
        // The start-up partition gives every file 0700 and refuses to change it.
        self.write("boot/limine.conf", files::LIMINE_MENU, 0o700)?;
        fs::create_dir_all(self.path("var/lib/pacman"))?;
        // Restore points hold the whole system, private files included.
        fs::set_permissions(self.path(".snapshots"), Permissions::from_mode(0o750))?;
        Ok(())
    }

    fn install(&self, folders: &Folders, names: &[&str], tell: Tell) -> Result<()> {
        // In the new system's /tmp, which is only memory and goes at the end.
        self.write("tmp/install.conf", &folders.pacman_conf(&self.root), 0o644)?;
        let settings = format!("{}/tmp/install.conf", self.root);
        let mut c = apart(&["/usr/bin/pacman", "--root", &self.root]);
        c.args(["--config", &settings, "--noconfirm", "--noprogressbar"])
            // It limits downloads, by a user the live system may not have.
            // Nothing is downloaded here.
            .args(["--disable-sandbox", "--sync", "--refresh"])
            .args(names);
        let mut counter = Counter::default();
        let mut line = |line: &str| {
            if let Some(progress) = counter.line(line) {
                tell(progress);
            }
        };
        finish_telling(c, "pacman", None, Some(&mut line))?;

        // pacman now takes everything we named as chosen by hand. Put back as
        // "needed by something" whatever is, so removing that removes these.
        let chosen = self.ask(&["pacman", "--query", "--quiet", "--explicit"])?;
        let alone = self.ask(&["pacman", "-Qqett"])?;
        let alone = alone.lines().collect::<Vec<_>>();
        let needed = chosen.lines().filter(|name| !alone.contains(name));
        let args = ["pacman", "--database", "--quiet", "--asdeps"];
        self.run(&args.into_iter().chain(needed).collect::<Vec<_>>(), None)
    }

    /// pacman carries on when a hook fails, so look at what the hooks made.
    fn check_start_up(&self, ids: &Ids) -> Result<()> {
        let menu = fs::read_to_string(self.path("boot/limine.conf"))?;
        for file in files::check_menu(&menu, ids)? {
            let size = fs::metadata(self.path("boot").join(&file)).map_or(0, |m| m.len());
            ensure!(size > 0, "The start-up file {file} is missing");
        }
        let limine = fs::read(self.path("usr/share/limine/BOOTX64.EFI"))?;
        let installed = fs::read(self.path("boot/EFI/BOOT/BOOTX64.EFI"))
            .context("Limine was not put on the disk")?;
        ensure!(installed == limine, "Limine was not copied whole");
        let machine = fs::read_to_string(self.path("etc/machine-id"))?;
        ensure!(machine.trim() == ids.machine, "The machine ID changed");
        Ok(())
    }

    /// The rest, some of it in place of files the packages brought.
    fn write_after(&self, ids: &Ids, settings: &Settings) -> Result<()> {
        self.write("etc/fstab", &files::fstab(ids), 0o644)?;
        self.write("etc/hostname", "tenrin\n", 0o644)?;
        let locale = &settings.locale;
        self.write("etc/locale.conf", &format!("LANG={locale}\n"), 0o644)?;
        self.add_to("etc/locale.gen", &format!("\n{locale} UTF-8\n"))?;
        self.run(&["locale-gen"], None)?;
        let time = self.path("etc/localtime");
        if time.symlink_metadata().is_ok() {
            fs::remove_file(&time)?;
        }
        symlink("../usr/share/zoneinfo/UTC", time)?;
        // Installing needs no network, so the clock waits on UTC. The first
        // connection finds this, sets the zone and removes it
        // (tenrin-desktop's tenrin-time-zone).
        self.write("var/lib/tenrin/time-zone-pending", "", 0o644)?;
        self.write("etc/nftables.conf", files::FIREWALL, 0o644)?;
        self.write("etc/snapper/configs/root", files::SNAPPER, 0o640)?;
        self.write("etc/conf.d/snapper", files::SNAPPER_LIST, 0o644)
    }

    fn set_up_pacman(&self, folders: &Folders) -> Result<()> {
        self.add_to("etc/pacman.conf", files::TENRIN_REPOSITORY)?;
        self.write("etc/pacman.d/mirrorlist", files::MIRRORS, 0o644)?;
        // Nothing publishes Tenrin's packages yet, so updates come from the
        // ones the stick brought (files::TENRIN_MIRRORS).
        folders
            .keep_tenrin(&self.path(packages::KEPT))
            .context("Could not keep Tenrin's packages")?;
        self.write(
            "etc/pacman.d/tenrin-mirrorlist",
            files::TENRIN_MIRRORS,
            0o644,
        )?;
        // Made here, not copied: part of it is a private key.
        self.run(&["pacman-key", "--init"], None)?;
        self.run(&["pacman-key", "--populate", "archlinux", "tenrin"], None)
    }

    fn add_person(&self, password: &[u8], settings: &Settings) -> Result<()> {
        let user = settings.username.as_str();
        for file in ["etc/passwd", "etc/group"] {
            check_unused(user, &fs::read_to_string(self.path(file))?)?;
        }
        self.write("etc/sudoers.d/10-tenrin-wheel", files::SUDO, 0o440)?;
        let mut args = vec!["useradd", "--create-home", "--groups", "wheel"];
        args.extend(["--shell", "/usr/bin/bash"]);
        args.extend(["--comment", &settings.full_name, user]);
        self.run(&args, None)?;
        let line = Secret::join(&[user.as_bytes(), b":", password, b"\n"]);
        self.run(&["chpasswd"], Some(line.bytes()))?;
        self.run(&["passwd", "--lock", "root"], None)?;

        // The folder is new, so this is the person's own file being made, not
        // one of theirs being changed.
        let config = format!("home/{user}/.config");
        let own = format!("{config}/hypr/custom.lua");
        self.write(&own, &files::hyprland_layout(settings), 0o644)?;
        let owner = format!("{user}:{user}");
        self.run(
            &["chown", "--recursive", &owner, &format!("/{config}")],
            None,
        )
    }

    /// The disk's password leads straight to this person's desktop. Tenrin's
    /// sign-in screen asks only after they sign out or the desktop stops. It
    /// takes the first text screen's place; the others stay as text.
    fn set_up_sign_in(&self, settings: &Settings) -> Result<()> {
        let user = settings.username.as_str();
        self.run(&["tenrin-signin-config", user, "--enable"], None)?;
        let made = fs::read_to_string(self.path("etc/greetd/config.toml"))?;
        ensure!(
            made.contains("[initial_session]") && made.contains(&format!("user = \"{user}\"")),
            "The sign-in screen does not know the new person"
        );
        // What greetd starts has to be there, or signing out leads nowhere.
        ensure!(
            made.contains("\"/usr/lib/tenrin/tenrin-signin\"")
                && fs::exists(self.path("usr/lib/tenrin/tenrin-signin-screen"))?,
            "The sign-in screen is missing"
        );
        self.run(
            &["systemctl", "is-enabled", "--quiet", "greetd.service"],
            None,
        )
    }

    fn switch_on_services(&self, services: &[&str]) -> Result<()> {
        self.run(&[&["systemctl", "enable"], services].concat(), None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finishing_needs_a_file_system_that_takes_writes() {
        let shared = Path::new("/dev/shm");
        if shared.is_dir() {
            finish_writing(&fs::File::open(shared).unwrap()).unwrap();
        }
    }
}
