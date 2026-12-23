# Definitions

One TOML file for each package, installed in `/usr/share/splashos/registry`.
A definition says where a configuration file is and how it is written. What is
in it - settings, defaults, descriptions - the registry reads from the file
itself, so a definition is short and does not get old when the program does.

```toml
name = "example"                      # its folder in /system, lower case
description = "What it is, in a few words"

[[file]]
name = "main"                         # its folder in /system/example;
                                      # not needed when there is one file
path = "/etc/example/main.conf"       # not there: not shown
format = "ini"                        # see below
description = "What this file is for"
documentation = "man example.conf"
comments = "defaults"                 # "#Key=value" shows the default;
                                      # else it is only an example
dropins = ["/usr/lib/example/main.conf.d", "/etc/example/main.conf.d"]
                                      # files that add to it; changes go to
                                      # zz-registry.conf in the last folder
reload = ["systemctl", "try-restart", "example.service"]
early = true                          # it runs before changes are made again
                                      # at boot: reload it then, too
effect = "After logging in again"     # when a change counts, if not at once
readonly = "Change it in Settings"    # only shown, and why

[file.keys."Section/Key"]             # only what the file does not say
description = "What it does"
kind = "integer"                      # text, bool, integer, number, choice
default = "5"
min = 1
max = 10
choices = ["yes", "no"]               # with bool (on first) and choice the
                                      # only ones, else suggestions
```

| Format | Looks like |
|--------|------------|
| `ini` | `[Section]`, `Key=value`; also without sections, and with `name = {` … `}` inside one |
| `words` | `Key value`; blocks `<Name>` … `</Name>` |
| `colon` | `key: value` |
| `lines` | one entry a line; only shown |

`kernel.toml` describes parameters of the kernel, by their name
(`["vm.swappiness"]`), with the same fields as `keys`.

Only add a setting to `keys` when its description helps, and only give it a
`kind` when the program accepts nothing else. `cargo test` checks the files.
