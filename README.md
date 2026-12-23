# Registry

The settings of a SplashOS system in one tree, for a program (`registry`) and
for the Registry page of
[SplashSettings](https://github.com/MVDW-SplashOS/SplashSettings).

| Folder | What | Kept in |
|--------|------|---------|
| `/system` | configuration files in `/etc`: systemd, NetworkManager, BlueZ, CUPS, … | the files themselves |
| `/kernel` | parameters of the kernel | `/proc/sys` |
| `/desktop` | your settings of the desktop and its apps | GSettings |

The files stay the truth: the registry has no database of its own that can say
something else, and changes made with an editor are simply there.

```
registry list /system/systemd/logind/Login
registry info /kernel/vm/swappiness
registry set /system/systemd/logind/Login/HandlePowerKey suspend
registry reset /system/systemd/logind/Login/HandlePowerKey
registry search power key
registry changes
registry export > mine.json          # and: registry import mine.json
```

`/system` and `/kernel` ask for an administrator's password (`pkexec`). With
`--json` as the first argument `list`, `get`, `search` and `changes` are for
programs; Settings uses that.

## How it works

- **Only the setting changes** (`src/text.rs`). A file is a list of lines; one
  line is replaced or added, next to the comment that describes it. Comments,
  order and whatever the registry does not understand stay. After a reset the
  file is what it was, byte for byte.
- **Values are text**, as the file has them. Whether `1` is a number or "yes"
  is for the program that reads it. A definition can say what fits.
- **The files describe themselves.** Settings that are only in a comment
  (`#Name=…`) are shown too, with the comment above them as their description.
  A definition (`definitions/`) says where a file is, how it is written and
  who has to read it again.
- **Drop-ins.** For programs that have them, changes go to a file of their own
  (`…/logind.conf.d/zz-registry.conf`).
- **Changes come back after a restart.** `/etc` of SplashOS is the image's
  again at every start. `/var/lib/splashos/registry/changes.json` has each
  change with what it replaced; `splash-registry.service` makes them again
  early in the boot. A newer image keeps its own new settings that way.
- **All or nothing.** Several settings at once are all checked first. Files are
  replaced in one go, with their owner and mode.

Does the computer no longer start as it should? Start it with
`splashos.registry=off` on the kernel command line: nothing is changed.

## What is not in it

Accounts, passwords, PAM, polkit and D-Bus rules: one mistake there locks
everybody out, and Settings has pages for accounts. Lists and scripts that are
no settings (`services`, `protocols`, `profile`, fonts, certificates). What
only counts before changes are made again at boot (`fstab`, `locale.conf`) or
has its own page in Settings (the computer's name) is shown but not changed.

Settings of apps that people install themselves are the next step: `/apps`,
from their GSettings and from what they declare to Settings
(`share/splashos/settings`).

## Development

```
cargo test
cargo run -- --root COPY list /system     # another system, without root
```

`--root` needs `definitions/` as `COPY/usr/share/splashos/registry`. With such
a copy of a real `/etc`, `REGISTRY_ROOT=COPY cargo test -- --ignored` changes
and resets every setting in it. Overwrites the copy, so never use `/`.

Before 2026-12 this was a Python program; it is in the git history.
