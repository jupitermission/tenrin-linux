//! The answers the system step needs, checked before anything is erased.
use anyhow::{ensure, Context, Result};
use std::path::Path;

pub struct Settings {
    pub full_name: String,
    pub username: String,
    /// The desktop's name for the keyboard layout, such as gb.
    pub layout: String,
    /// Such as en_GB.UTF-8.
    pub locale: String,
}

/// A keyboard layout, and which characters a password may use with it. The
/// password is typed on the text screen and in the desktop, so both must make
/// the character with one key press, Shift and AltGr allowed, and no dead key.
struct Layout {
    /// The desktop's name for it.
    desktop: &'static str,
    /// The text screen's. Only pairs systemd itself lists as the same keyboard.
    console: &'static str,
    /// Printable ASCII that one of the two can't type that way.
    without: &'static str,
    /// Characters beyond ASCII that both make without AltGr.
    extra: &'static str,
}

const fn layout(
    desktop: &'static str,
    console: &'static str,
    without: &'static str,
    extra: &'static str,
) -> Layout {
    Layout {
        desktop,
        console,
        without,
        extra,
    }
}

/// The characters were worked out from the keymaps in kbd 2.10.0 and
/// xkeyboard-config 2.49, key by key, not from what is printed on keyboards.
const LAYOUTS: [Layout; 14] = [
    layout("be", "be-latin1", "`~", "£§°²³µàçèéù"),
    layout("de", "de-latin1", "^`~", "§°ÄÖÜßäöü"),
    layout("dk", "dk-latin1", "^`~", "¤§½ÅÆØåæø"),
    layout("es", "es", "^`", "¡ª·º¿ÇÑçñ"),
    layout("fi", "fi", "^`~", "¤§½ÄÅÖäåö"),
    layout("fr", "fr-latin1", "^`~", "£§°²µàçèéù"),
    layout("gb", "uk", "", "£¬"),
    layout("ie", "ie", "", "£¬"),
    layout("it", "it", "", "£§°àçèéìòù"),
    layout("nl", "nl", "`", "§°±"),
    layout("no", "no", "^`~", "ÅÆØåæø"),
    layout("pt", "pt-latin1", "^`~", "ª«º»Çç"),
    layout("se", "sv-latin1", "^`~", "§ÄÅÖäåö"),
    layout("us", "us", "", ""),
];

/// A choice on the first question. The language follows the keyboard, so
/// Belgium's one layout is there twice.
pub(crate) struct Keyboard {
    pub name: &'static str,
    pub layout: &'static str,
    pub locale: &'static str,
}
const fn keyboard(name: &'static str, layout: &'static str, locale: &'static str) -> Keyboard {
    Keyboard {
        name,
        layout,
        locale,
    }
}
pub(crate) const KEYBOARDS: [Keyboard; 15] = [
    keyboard("English (UK)", "gb", "en_GB.UTF-8"),
    keyboard("English (US)", "us", "en_US.UTF-8"),
    keyboard("English (Ireland)", "ie", "en_IE.UTF-8"),
    keyboard("Belgian (Dutch)", "be", "nl_BE.UTF-8"),
    keyboard("Belgian (French)", "be", "fr_BE.UTF-8"),
    keyboard("Danish", "dk", "da_DK.UTF-8"),
    keyboard("Dutch", "nl", "nl_NL.UTF-8"),
    keyboard("Finnish", "fi", "fi_FI.UTF-8"),
    keyboard("French", "fr", "fr_FR.UTF-8"),
    keyboard("German", "de", "de_DE.UTF-8"),
    keyboard("Italian", "it", "it_IT.UTF-8"),
    keyboard("Norwegian", "no", "nb_NO.UTF-8"),
    keyboard("Portuguese", "pt", "pt_PT.UTF-8"),
    keyboard("Spanish", "es", "es_ES.UTF-8"),
    keyboard("Swedish", "se", "sv_SE.UTF-8"),
];

/// The text screen's name for a layout, or an error for one that isn't known.
#[cfg(not(feature = "rehearsal-hooks"))]
pub(crate) fn console_name(layout: &str) -> Result<&'static str> {
    Ok(known(layout)?.console)
}
fn known(layout: &str) -> Result<&'static Layout> {
    LAYOUTS
        .iter()
        .find(|known| known.desktop == layout)
        .with_context(|| format!("Unknown keyboard layout: {layout}"))
}
/// What a person calls it.
fn plain_name(layout: &str) -> &str {
    if layout == "be" {
        return "Belgian";
    }
    KEYBOARDS
        .iter()
        .find(|k| k.layout == layout)
        .map_or(layout, |k| k.name)
}

/// A username from a full name: its first word in small plain letters. Empty
/// when nothing in it can be used, and then the person types one.
pub(crate) fn username_from(full_name: &str) -> String {
    let mut name = String::new();
    for c in full_name.split_whitespace().next().unwrap_or("").chars() {
        for c in c.to_lowercase() {
            match c {
                'a'..='z' => name.push(c),
                '0'..='9' | '-' if !name.is_empty() => name.push(c),
                _ => name.push_str(without_accent(c)),
            }
        }
    }
    // Every character is a plain one, so this can't cut one in two.
    name.truncate(31);
    name.trim_end_matches('-').to_owned()
}
fn without_accent(c: char) -> &'static str {
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' | 'ǎ' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ď' | 'đ' | 'ð' => "d",
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ĥ' | 'ħ' => "h",
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'ĵ' => "j",
        'ķ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'œ' => "oe",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
        'ß' => "ss",
        'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
        'þ' => "th",
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'ŵ' | 'ẁ' | 'ẃ' | 'ẅ' => "w",
        'ý' | 'ÿ' | 'ŷ' | 'ỳ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        _ => "",
    }
}

/// Accounts and groups the packages make, and some kept for what's coming. The
/// new system's own list is looked at too, but only exists after the erase.
const TAKEN: &[&str] = &[
    "adm",
    "alpm",
    "audio",
    "avahi",
    "bin",
    "clock",
    "cups",
    "daemon",
    "dbus",
    "disk",
    "empower",
    "floppy",
    "ftp",
    "games",
    "git",
    "greeter",
    "http",
    "input",
    "kmem",
    "kvm",
    "lock",
    "log",
    "lp",
    "mail",
    "mem",
    "network",
    "nobody",
    "optical",
    "pcscd",
    "polkitd",
    "power",
    "proc",
    "render",
    "rfkill",
    "root",
    "rtkit",
    "scanner",
    "seat",
    "sgx",
    "smmsp",
    "storage",
    "sys",
    "systemd-coredump",
    "systemd-imds",
    "systemd-journal",
    "systemd-journal-remote",
    "systemd-network",
    "systemd-oom",
    "systemd-resolve",
    "systemd-timesync",
    "tenrin",
    "tss",
    "tty",
    "users",
    "utmp",
    "uucp",
    "uuidd",
    "video",
    "wheel",
];

impl Settings {
    pub(crate) fn check(&self) -> Result<()> {
        self.check_names()?;
        self.keyboard()?;
        self.check_language()
    }

    pub(crate) fn check_names(&self) -> Result<()> {
        self.check_full_name()?;
        self.check_username()
    }

    pub(crate) fn check_full_name(&self) -> Result<()> {
        let name = &self.full_name;
        // A colon or a line break would end the field in /etc/passwd, and a
        // comma the name inside it.
        // In bytes, as that is what the account's file has room for. One letter
        // of some alphabets takes three or four.
        ensure!(
            name.len() <= 128,
            "The full name is too long. Use a shorter one"
        );
        ensure!(
            !name.trim().is_empty()
                && name.trim() == name
                && !name.chars().any(|c| c.is_control() || ":,".contains(c)),
            "The full name can't be empty or contain a colon or a comma"
        );
        Ok(())
    }

    fn check_username(&self) -> Result<()> {
        let user = self.username.as_bytes();
        ensure!(
            user.first().is_some_and(u8::is_ascii_lowercase)
                && user.len() <= 31
                && user
                    .iter()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"-_".contains(c)),
            "The username must start with a small letter, then only small letters, numbers, - and _, up to 31"
        );
        ensure!(
            !TAKEN.contains(&self.username.as_str()),
            "The system uses the username {} itself",
            self.username
        );
        Ok(())
    }

    fn check_language(&self) -> Result<()> {
        let (language, country) = self
            .locale
            .strip_suffix(".UTF-8")
            .and_then(|l| l.split_once('_'))
            .unwrap_or_default();
        ensure!(
            (2..=3).contains(&language.len())
                && language.bytes().all(|c| c.is_ascii_lowercase())
                && country.len() == 2
                && country.bytes().all(|c| c.is_ascii_uppercase()),
            "The language setting must look like en_GB.UTF-8"
        );
        Ok(())
    }

    /// Against the live system's list, as the new one has the same languages.
    pub(crate) fn check_locale_exists(&self, known: &Path) -> Result<()> {
        ensure!(
            known.join(self.locale.trim_end_matches(".UTF-8")).is_file(),
            "There is no language setting called {}",
            self.locale
        );
        Ok(())
    }

    pub(crate) fn console_layout(&self) -> Result<&'static str> {
        Ok(self.keyboard()?.console)
    }

    fn keyboard(&self) -> Result<&'static Layout> {
        known(&self.layout)
    }

    /// The password is typed at the disk prompt and the sign-in, and passed to
    /// chpasswd as one line. The errors never say which character was wrong.
    pub(crate) fn check_password(&self, password: &[u8]) -> Result<()> {
        let keyboard = self.keyboard()?;
        let text = std::str::from_utf8(password).ok();
        let text = text.filter(|t| t.len() <= LONGEST && !t.chars().any(char::is_control));
        let text = text
            .context("The password can't be very long or contain anything that can't be typed")?;
        ensure!(
            text.chars().count() >= SHORTEST,
            "The password needs at least {SHORTEST} characters"
        );
        ensure!(
            text.chars().all(|c| match c {
                ' '..='~' => !keyboard.without.contains(c),
                _ => keyboard.extra.contains(c),
            }),
            "The password can't have a character that the {} keyboard layout doesn't type \
             the same way at the disk prompt and in the desktop. Use other letters or signs",
            plain_name(&self.layout)
        );
        Ok(())
    }
}

/// Refuses a name the new system has already given to an account or a group.
/// `accounts` is the text of its passwd and group files.
pub(crate) fn check_unused(username: &str, accounts: &str) -> Result<()> {
    ensure!(
        !accounts
            .lines()
            .any(|line| line.split(':').next() == Some(username)),
        "The system uses the username {username} itself"
    );
    Ok(())
}

/// The fewest characters in a password (decided 2026-12-18).
const SHORTEST: usize = 8;
/// The longest password, in bytes.
pub(crate) const LONGEST: usize = 256;

/// Text that holds a password or recovery key, wiped when it goes out of use.
/// Its room is made once and never grows, as growing would leave a copy behind.
pub struct Secret(Vec<u8>);

impl Secret {
    pub(crate) fn join(parts: &[&[u8]]) -> Self {
        // The full size first: growing would leave a copy behind.
        let mut text = Vec::with_capacity(parts.iter().map(|p| p.len()).sum());
        for part in parts {
            text.extend_from_slice(part);
        }
        Self(text)
    }
    #[cfg(any(test, feature = "rehearsal-hooks"))]
    pub(crate) fn from_bytes(bytes: &[u8]) -> Self {
        let mut text = Vec::with_capacity(bytes.len());
        text.extend_from_slice(bytes);
        Self(text)
    }
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
    /// An empty one to type into.
    pub(crate) fn empty() -> Self {
        Self(Vec::with_capacity(LONGEST))
    }
    /// Exactly `length` bytes, read straight into place.
    #[cfg(not(feature = "rehearsal-hooks"))]
    pub(crate) fn read(from: &mut impl std::io::Read, length: usize) -> Result<Self> {
        ensure!(
            (1..=LONGEST).contains(&length),
            "The secret has the wrong length"
        );
        let mut secret = Self(vec![0; length]);
        from.read_exact(&mut secret.0)
            .context("The secret did not arrive")?;
        Ok(secret)
    }
    /// Reads up to `LONGEST` bytes into pre-allocated memory and trims trailing
    /// line endings in place, so the secret never passes through a `String`.
    pub(crate) fn read_trimmed(from: &mut impl std::io::Read) -> Result<Self> {
        let mut secret = Self(Vec::with_capacity(LONGEST));
        let mut buf = [0u8; 64];
        loop {
            let n = from.read(&mut buf)?;
            if n == 0 {
                break;
            }
            if secret.0.len() + n > secret.0.capacity() {
                wipe(&mut buf);
                anyhow::bail!("The secret is too long");
            }
            secret.0.extend_from_slice(&buf[..n]);
            wipe(&mut buf);
        }
        while secret
            .0
            .last()
            .is_some_and(|&b| matches!(b, b'\n' | b'\r' | b' '))
        {
            if let Some(last) = secret.0.last_mut() {
                unsafe { std::ptr::write_volatile(last, 0) };
            }
            secret.0.pop();
        }
        Ok(secret)
    }
    /// False when there is no room left; nothing is added then.
    pub(crate) fn push(&mut self, c: char) -> bool {
        if self.0.len() + c.len_utf8() > self.0.capacity() {
            return false;
        }
        let mut bytes = [0; 4];
        self.0
            .extend_from_slice(c.encode_utf8(&mut bytes).as_bytes());
        wipe(&mut bytes);
        true
    }
    #[cfg(not(feature = "rehearsal-hooks"))]
    pub(crate) fn push_raw_byte(&mut self, b: u8) {
        if self.0.len() < self.0.capacity() {
            self.0.push(b);
        }
    }
    /// Takes off the last character.
    pub(crate) fn pop(&mut self) {
        let start = (0..self.0.len())
            .rev()
            .find(|&i| self.0[i] & 0xc0 != 0x80)
            .unwrap_or(0);
        wipe(&mut self.0[start..]);
        self.0.truncate(start);
    }
    pub(crate) fn clear(&mut self) {
        wipe(&mut self.0);
        self.0.clear();
    }
    /// How many characters.
    pub(crate) fn count(&self) -> usize {
        self.0.iter().filter(|&b| b & 0xc0 != 0x80).count()
    }
}
impl Drop for Secret {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}
/// Zeros that the compiler must write even though nothing reads them.
pub(crate) fn wipe(bytes: &mut [u8]) {
    for byte in bytes {
        unsafe { std::ptr::write_volatile(byte, 0) }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn good() -> Settings {
        Settings {
            full_name: "Ada O'Néill-Smith".into(),
            username: "ada".into(),
            layout: "gb".into(),
            locale: "en_GB.UTF-8".into(),
        }
    }
    fn refused(change: impl FnOnce(&mut Settings)) -> String {
        let mut s = good();
        change(&mut s);
        s.check().unwrap_err().to_string()
    }
    #[test]
    fn accepts_ordinary_answers() {
        good().check().unwrap();
        let mut s = good();
        s.username = "a-b_9".into();
        s.locale = "fil_PH.UTF-8".into();
        s.check().unwrap();
    }
    #[test]
    fn refuses_unsafe_names() {
        for name in ["", " ", "Ada ", "A:B", "A,B", "A\nB"] {
            assert!(refused(|s| s.full_name = name.into()).contains("full name"));
        }
        // 43 characters, 129 bytes.
        assert!(refused(|s| s.full_name = "花".repeat(43)).contains("too long"));
        let long = "a".repeat(32);
        for name in ["", "Ada", "9a", "-a", "_a", "a b", "a:b", "é", "a.b", &long] {
            assert!(refused(|s| s.username = name.into()).contains("small letter"));
        }
        for name in ["root", "cups", "wheel", "systemd-network", "greeter"] {
            assert!(refused(|s| s.username = name.into()).contains("itself"));
        }
        let accounts = "root:x:0:0::/root:/bin/bash\nwheel:x:998:\n";
        check_unused("roo", accounts).unwrap();
        assert!(check_unused("wheel", accounts).is_err());
    }
    #[test]
    fn knows_each_layouts_console_name() {
        assert_eq!(good().console_layout().unwrap(), "uk");
        for layout in ["uk", "", "xx", "gb\n"] {
            assert!(refused(|s| s.layout = layout.into()).contains("Unknown keyboard layout"));
        }
    }
    #[test]
    fn refuses_odd_locales() {
        for locale in [
            "",
            "en_GB",
            "en.UTF-8",
            "EN_gb.UTF-8",
            "en_GB.UTF-8 x",
            "../x_GB.UTF-8",
        ] {
            assert!(refused(|s| s.locale = locale.into()).contains("language setting"));
        }
        assert!(good().check_locale_exists(Path::new("/nowhere")).is_err());
    }
    #[test]
    fn refuses_passwords_that_cannot_be_typed() {
        let long = [b'a'; 257];
        for bad in [&b"abcdefg\nh"[..], b"abcdefg\0h", b"\xffabcdefgh", &long] {
            let error = good().check_password(bad).unwrap_err().to_string();
            assert!(error.starts_with("The password can't be very long"));
        }
        // Characters, not bytes: each £ is two.
        for short in ["", "1234567", "£££££££"] {
            let error = good().check_password(short.as_bytes()).unwrap_err();
            assert_eq!(
                error.to_string(),
                "The password needs at least 8 characters"
            );
        }
        good().check_password("££££££££".as_bytes()).unwrap();
        assert_eq!(Secret::join(&[b"a", b":", b"b"]).bytes(), b"a:b");
    }
    #[test]
    fn passwords_suit_the_keyboard_layout() {
        let mut s = good();
        for (layout, name, fine, refused) in [
            ("gb", "English (UK)", "Te#n£@~\"rin9: ^`|\\¬", "é€"),
            ("us", "English (US)", "Te#n@~\"rin9: ^`|\\", "£é€"),
            ("fr", "French", "Te#n@\"rin9: |\\{éàç£", "^`~êñ"),
            ("de", "German", "Te#n@\"rin9: |\\{äßÜ§", "^`~é£"),
        ] {
            s.layout = layout.into();
            s.check_password(fine.as_bytes()).unwrap();
            // An emoji, and e with its accent as a character of its own.
            for c in refused.chars().chain("🔑\u{301}\u{a0}".chars()) {
                let error = s.check_password(format!("Qz7Qz7Qz{c}").as_bytes());
                let error = error.unwrap_err().to_string();
                assert!(error.contains(&format!("the {name} keyboard")), "{c}");
                assert!(!error.contains(c) && !error.contains("Qz7"), "{error}");
            }
        }
        s.layout = "xx".into();
        assert!(s.check_password(b"abcdefgh").is_err());
    }
    #[test]
    fn every_layout_is_offered_with_its_language() {
        assert_eq!(KEYBOARDS[0].name, "English (UK)");
        let mut s = good();
        for k in &KEYBOARDS {
            s.layout = k.layout.into();
            s.locale = k.locale.into();
            s.check().unwrap();
        }
        for known in LAYOUTS {
            let offered = KEYBOARDS.iter().filter(|k| k.layout == known.desktop);
            let languages = offered.map(|k| k.locale).collect::<Vec<_>>();
            if known.desktop == "be" {
                assert_eq!(languages, ["nl_BE.UTF-8", "fr_BE.UTF-8"]);
            } else {
                assert_eq!(languages.len(), 1, "{}", known.desktop);
            }
        }
        assert_eq!(plain_name("be"), "Belgian");
    }
    #[test]
    fn makes_a_username_from_a_name() {
        for (name, username) in [
            ("Ada Lovelace", "ada"),
            ("  Éamon Ó Néill ", "eamon"),
            ("O'Néill", "oneill"),
            ("Jean-Luc", "jean-luc"),
            ("ÅSE-", "ase"),
            ("Weiß", "weiss"),
            ("Þór Æsir", "thor"),
            ("Łukasz", "lukasz"),
            // Its accent is a character of its own.
            ("Ame\u{301}lie", "amelie"),
            ("4Ada2", "ada2"),
            ("-_9", ""),
            ("花子", ""),
            ("", ""),
        ] {
            assert_eq!(username_from(name), username, "{name}");
        }
        assert_eq!(username_from(&"ß".repeat(40)).len(), 31);
    }
    #[test]
    fn a_typed_password_never_moves_or_stays() {
        let mut secret = Secret::empty();
        let place = secret.0.as_ptr();
        for c in "aé£".chars() {
            assert!(secret.push(c));
        }
        assert_eq!((secret.count(), secret.bytes().len()), (3, 5));
        secret.pop();
        assert_eq!(secret.bytes(), "aé".as_bytes());
        while secret.push('x') {}
        assert_eq!(secret.bytes().len(), LONGEST);
        assert!(!secret.push('é'));
        assert_eq!(secret.0.as_ptr(), place);
        secret.clear();
        secret.pop();
        assert_eq!(secret.count(), 0);
        // The room it used, after clearing.
        let all = unsafe { std::slice::from_raw_parts(place, LONGEST) };
        assert!(all.iter().all(|&b| b == 0));
    }
    #[test]
    fn every_layout_types_letters_and_numbers() {
        let mut s = good();
        for known in LAYOUTS {
            s.layout = known.desktop.into();
            s.check_password(b"abcxyzABCXYZ 0123456789").unwrap();
            assert!(known.without.is_ascii());
            assert!(known
                .extra
                .chars()
                .all(|c| !c.is_ascii() && !c.is_control()));
        }
    }
}
