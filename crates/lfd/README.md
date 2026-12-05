# lfd: Inspect macOS uninstall leftovers

[简体中文](README.zh.md)

`lfd` is a terminal tool for checking whether an application's main program is present and inspecting possible artifacts. Discovery is read-only; confirmed cleanup can move an eligible app container to Trash. Run it from the workspace root in an interactive macOS terminal:

```sh
cargo run --locked --offline -p lfd
```

## Search prompt modes

The search prompt runs one of three modes. Press `Tab` to switch to the next mode without searching, and `Enter` to run the mode shown at the top of the prompt. Switching keeps the typed text. On a read-only results page, `b` returns to the prompt and keeps the selected mode; exact-search results have no return key and keep their existing shortcuts.

| Mode | Field label | `Enter` action |
| --- | --- | --- |
| Exact search | Exact name or identifier | Exact lookup. Only this mode can lead to cleanup. |
| Fuzzy search | Name fragment | Read-only name-fragment search. |
| Leftover scan | No field; the input is hidden and ignored | Read-only scan for leftover candidates. |

`Esc` quits from the prompt. `F2` and `F3` remain compatibility shortcuts for the leftover scan and fuzzy search: each selects its mode and runs it. They are not shown in the interface.

For an exact search, enter an application name, exact Bundle ID, command name, exact Homebrew package name, or exact `.pkg` package ID, then press `Enter`. `lfd` does not take command-line arguments or accept paths as queries. If distinct identities match, choose one with `↑`/`↓` and `Enter`; filename-only artifacts are not assigned to the chosen identity.

If a container directory exactly matches the queried Bundle ID, it can also appear when several identities match. If the chosen identity has no matching application metadata, the container appears as a separate, view-only query match.

Use `↑`/`↓` to browse the results. The evidence pane shows the focused item's full path, match evidence, type, and risk. It appears beside the list in wide terminals and below it in narrow terminals. `PgUp`/`PgDn` scroll the evidence. Press `i` if locations could not be checked to inspect their paths and errors separately. Press `q` or `Esc` to quit from results; press `Esc` to quit from the search prompt.

- **Related items**: a matching main program was found in the checked locations.
- **Leftover candidates**: no matching main program was found in the checked locations. This does not prove that the application was uninstalled or that its files are safe to remove.
- **Possible matches**: no matching main program was found, but a required main-program check could not be completed. A problem checking an unrelated user data location does not make the main-program check incomplete.

## Interface language

The terminal interface supports English and Simplified Chinese. To choose a language for one launch:

```sh
LFD_LANG=zh-CN cargo run --locked --offline -p lfd
LFD_LANG=en cargo run --locked --offline -p lfd
```

A supported `LFD_LANG` value takes priority. Otherwise, `lfd` uses the first non-blank value from `LC_ALL`, `LC_MESSAGES`, and `LANG`, in that order. For example, `zh_CN.UTF-8`, `zh-SG`, and `zh-Hans` select Simplified Chinese. English is the fallback when the locale is missing or unsupported. System diagnostic details can appear in the language supplied by macOS.

See the [terminal language decision](../../docs/adr/2026-11-29-lfd-terminal-language.md).

## Read-only shortcuts and search scope

On either read-only results page, use `↑`/`↓` to browse and `PgUp`/`PgDn` to scroll the evidence. Press `i` to open the list of checks that could not be completed, and `i` again to return to the results. Press `b` to return to the prompt without clearing the input, or `q` or `Esc` to quit. You cannot select items for cleanup on these pages.

- **Leftover scan.** Checks immediate entry names in `~/Library/Caches`, `~/Library/Logs`, and `~/Library/Saved Application State`. In Saved Application State, an entry must end in `.savedState`; the suffix is removed before checking the name. The remaining name must have the shape of a Bundle ID: at least two dot-separated parts containing only ASCII letters, digits, or hyphens. The name suggests a Bundle ID; it does not verify ownership. For each distinct ID, `lfd` uses the same app, command, Homebrew, and registered `.pkg` program checks used for app containers. It omits entries when a main program is found, shows a leftover candidate when the checks complete without finding one, and shows a possible match when a required check cannot be completed. The evidence distinguishes a failure linked to the selected ID from failures the scan cannot link to that ID. Press `i` to inspect the paths and errors.

  The interface shows a scanning message before work begins. The scan inspects at most 2,000 immediate entries across the three directories and checks at most 50 distinct IDs. It stops starting new work after a 3-second budget. A directory read or program check already in progress is not interrupted, so this is not a fixed deadline. The result marks the scan incomplete if a limit leaves entries or IDs unchecked, or if a data location or entry cannot be checked. Entries whose IDs were not checked are not listed.
- **Fuzzy search.** Matches a non-empty, consecutive name fragment without regard to case. For example, `studio` matches `Visual Studio Code`, but `vsc` does not. Searches app directory names (without `.app`), `CFBundleDisplayName`, `CFBundleName`, and immediate entry names in the user data directories listed below. It keeps dots in ordinary names, so `node.js` can match `Node.js.app` and `SomeApp` can match `SomeApp.log`. It skips likely identifier keys: directory or link names, and names with a listed suffix removed, that have three or more Bundle ID parts. It does not search identifier fields, `PATH`, Homebrew records, `.pkg` receipts, shared reference contents, or the home directory itself. The scan limits for the leftover scan do not apply to fuzzy search. In exact search mode, use the full name or exact identifier with `Enter` to inspect an application and its related evidence.

## Exact search scope: main programs and entry names

| Checked location | What `lfd` checks |
| --- | --- |
| `/Applications`, `/Applications/Utilities`, `/System/Applications`, `/System/Applications/Utilities`, `~/Applications` | Immediate `.app` directories. `lfd` matches the directory name without `.app`, or reads `Contents/Info.plist` (up to 4 MiB) for `CFBundleDisplayName`, `CFBundleName`, and `CFBundleIdentifier`. Readable fields are used; missing metadata does not prevent a directory name match. It does not verify or launch the executable. |
| Directories on `PATH` | The entry with the queried command name. A command must be a regular file with at least one execute bit; `lfd` does not inspect or launch it. |
| `/opt/homebrew` and `/usr/local`: `Cellar/<formula>/<version>` and `Caskroom/<cask>` | Exact package name. A cask can also match an exact Bundle ID in its receipt's `uninstall` action's `quit` field. For formulae, `lfd` reads `INSTALL_RECEIPT.json` and checks immediate `bin` and `sbin` executables in each version. Without a usable record, only a same-named executable is reported, as name evidence. For casks, `lfd` reads `.metadata/INSTALL_RECEIPT.json` and checks `app` targets in the application directories (default `/Applications`). If a target is absent, it checks the staged app in that version's Caskroom directory. It also checks `binary` sources inside that version directory. Each record can be up to 4 MiB. |
| `~/Library/Application Support`, `~/Library/Group Containers`, `~/Library/Caches`, `~/Library/Logs` | Immediate entry names only. |
| `~/Library/Containers` | Immediate entry names. For a matching app container directory, `lfd` checks the specific macOS metadata file described under [Cleanup scope](#cleanup-scope). |
| `~/Library/Preferences`, `~/Library/Saved Application State` | Immediate entry names only, with `.plist` and `.savedState` respectively removed before matching. |
| `~/.config`, `~/.local/share`, `~/.local/state`, `~/.cache` | Immediate entry names only. |
| `~/.<name>` | For an unambiguous name query without a leading dot, check the single directory formed by adding a dot to the name. The volume determines case matching. The directory is a view-only filename match. |
| The current user's macOS private temporary directory (`getconf DARWIN_USER_TEMP_DIR`) | Immediate entry names only. `lfd` does not use `$TMPDIR` or search the system-wide temporary directory. |

Application-name comparisons ignore case. Bundle IDs from metadata match exactly, including case. If an exact metadata ID is found, it takes precedence over name matches. An artifact can match the exact Bundle ID from local metadata or the query by filename. Dotted queries shaped like Bundle IDs require an exact filename match. A typed identifier alone does not establish ownership. A path-name hit without matching metadata remains a filename-only match.

An exact Bundle ID from app metadata narrows discovery to applications. Without an exact app metadata or registered `.pkg` ID match, `lfd` checks applications, `PATH`, and the Homebrew locations above. A Homebrew record provides the paths to check for the main program. Missing records do not stop other checks. Homebrew global locations are view-only. `lfd` does not invoke Homebrew, access the network, or run scripts.

If a Caskroom directory matches the queried package name and its receipt is missing, the main-program check for that cask is incomplete. Press `i` to see the missing receipt path.

When checking a cask receipt by Bundle ID, invalid uninstall metadata makes the check incomplete. A valid receipt may omit a `quit` action.

Name lookup does not descend into user data directories or follow symbolic links, including command links on `PATH`. Matching user-data links can appear in the list with their targets uninspected. Missing search directories have no entries; read errors and failed metadata checks are reported separately. `lfd` does not search the whole home directory, browser data, or shell history.

## Registered `.pkg` receipts

`lfd` reads the registered receipt plists under `/private/var/db/receipts` (up to 4 MiB each). It matches an exact, case-sensitive `PackageIdentifier` or the recorded installer filename without `.pkg`, ignoring case for the latter. An installer filename that repeats the package ID does not make the ID case-insensitive. `lfd` uses macOS `/usr/bin/lsbom` to read the matching receipt's `.bom`, using `InstallPrefixPath` to determine the recorded locations. It does not open downloaded installers or run scripts. Without a matching receipt, the other searches still run.

Only currently existing recorded paths within the search scope above can appear in results. For a recorded `.app` path in an application directory, `lfd` checks the current bundle and reads its `Contents/Info.plist` without following symbolic links. A readable Bundle ID matching the package ID, or current metadata matching the recorded size and checksum, can corroborate the bundle. This does not verify its executable or prove current ownership. If a recorded `.app` path cannot be checked or its current bundle cannot be corroborated, `lfd` excludes it from the results and marks the main program check incomplete. Press `i` for the path and reason. The receipt alone, including a missing recorded path, does not establish whether the main program is present or absent. Receipts and receipt-matched paths are view-only.

For a recorded path directly inside a `PATH` directory, `lfd` checks whether the file is currently executable. The command name can differ from the search term. A missing or unreadable BOM, a path entry that cannot be read from the BOM output, or an error checking a recorded command path makes the main-program check incomplete if no program was found.

## Search scope: shared reference contents

Apart from the listed app bundle and app container metadata, Homebrew records, and `.pkg` receipt data, `lfd` reads contents only from these reference sources:

| Source | Files checked |
| --- | --- |
| OpenCode | `~/.config/opencode/cli.json` and `~/.config/opencode/tui.jsonc` only. |
| Pi | Regular files with a `.js` or `.ts` extension directly under `~/.pi/agent/extensions`. No nested extension directories or other file types. |

`lfd` looks for literal, bounded terms in UTF-8 text; names ignore case and Bundle IDs match exactly. It does not parse or execute the files. An occurrence can be a comment or incidental text, not necessarily an active reference. The evidence pane shows the path and matched term, not the file contents. The file remains view-only because a reference does not establish ownership.

`lfd` does not follow symbolic links to reference files or through their parent directories. Missing sources have no matches. Unreadable files, files larger than 1 MiB, and other failed checks are reported separately, not as successful searches with no matches.

## Cleanup scope

The normal build can move only `~/Library/Containers/<bundle-id>`, a whole application container directory in the current macOS account's home. Its `.com.apple.containermanagerd.metadata.plist` must be a readable, verifiable regular file (up to 4 MiB), with `MCMMetadataIdentifier` exactly matching the directory's Bundle ID, including case. `lfd` reads this one metadata file for ownership, not other container contents. Missing, unreadable, linked, mismatched, or otherwise unverifiable metadata or paths remain view-only. This evidence applies only to that container. Same-named caches, preferences, other application data, and shared `~/Library/Group Containers` remain view-only, as do shared references, receipts, global paths, and standalone symbolic links. A query, filename, or old receipt never authorizes cleanup.

To select a container, `lfd` must complete the main-program checks without finding a program. It checks the standard app directories, matching Homebrew installations, and exact command names on `PATH` and in `/usr/bin`, `/bin`, `/usr/sbin`, `/sbin`, `/usr/local/bin`, and `/opt/homebrew/bin`. It also checks registered `.pkg` receipt leads to app bundles and executables in those directories. These checks run even after an identity choice or an exact receipt match. An unreadable Cask receipt can leave a Bundle ID lookup incomplete. An existing main program or an incomplete check prevents selection.

Nothing is selected by default. Use `Space` to toggle an eligible item and `Enter` to review the selected paths. The review lists full paths, notes that directories include all descendants, and flags known effects such as moving retained user data. A selected parent is listed instead of any selected descendant. In displayed paths, a newline appears as `\n`, and a literal backslash as `\\`. Press `Enter` on the default **Cancel**, or `Esc`, to return without moving anything. To move the reviewed paths, choose **Move to Trash** with `→` and press `Enter`. The results show which paths moved and why others were skipped or failed.

Before a move, `lfd` checks main-program status again and rechecks the account, ancestor directories, and the source and metadata identities, types, ownership, and scope without following links. It uses the actual macOS account, not `HOME`, `PATH`, `TMPDIR`, or a fixture override, to authorize paths and locate the account's private `~/.Trash`. The Trash must be accessible and on the same volume. A conflict or failed move leaves the original in place; `lfd` does not overwrite, copy across volumes, request elevated privileges, or fall back to permanent deletion. Rechecking reduces but does not eliminate the chance that a path changes between the check and the move.

## Isolated cleanup verification

The `test-fixtures` build exercises the same container metadata and move checks under an isolated home and its private `.Trash`. Legacy preview fixtures also exercise parent/child deduplication and individual file moves using synthetic registration: `~/Library/Application Support/<bundle-id>` and its immediate regular files or directories, `~/Library/Preferences/<bundle-id>.plist`, and `~/Library/Caches/<bundle-id>`. These fixture-only paths and synthetic records never authorize cleanup in the normal build. Cleanup smoke tests do not move existing applications or user data.
