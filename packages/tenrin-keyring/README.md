# tenrin-keyring

The public key that signs Tenrin's packages, for pacman's keyring (after Arch's `archlinux-keyring`). Installs to `/usr/share/pacman/keyrings/`:

- `tenrin.gpg`: the public key
- `tenrin-trusted`: its fingerprint, which pacman trusts fully
- `tenrin-revoked`: fingerprints no longer trusted (empty)

On install and every update, `pacman-key --populate tenrin` reads them.

## The key

One signing key, ed25519, named "Tenrin Linux Package Signing", no expiry. The maintainer made it on their own machine (2026-12-08). Its private half lives there only, locked by a passphrase: never in this repository, a VM or CI. These files are its public half, put here by:

```
tools/export-key.sh # writes tenrin.gpg and tenrin-trusted, pins their sums
```

Bump `pkgver` (the date) whenever they change. `tools/sign-repo.sh` signs with the key named in `tenrin-trusted`.

To retire a key: move its fingerprint from `tenrin-trusted` to `tenrin-revoked`, add the new key, and release the package signed with the new key. Machines that missed that update trust the new key by hand once, as below.

## Using the repository

**Not yet:** Tenrin's packages aren't hosted anywhere. This is how it will work once they are.

```
[tenrin]
SigLevel = Required
Include = /etc/pacman.d/tenrin-mirrorlist
```

`SigLevel = Required`: every package and the index must be signed by a trusted key. The ISO and the installer set this up with the key already trusted. On an Arch install without them, trust the key once, by hand, then install both packages:

```
curl -LO https://raw.githubusercontent.com/jupitermission/tenrin-linux/main/packages/tenrin-keyring/tenrin.gpg
sudo pacman-key --add tenrin.gpg
sudo pacman-key --lsign-key <fingerprint from tenrin-trusted>
sudo pacman -Sy tenrin-keyring tenrin-mirrorlist
```
