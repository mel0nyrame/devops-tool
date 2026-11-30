# Choose the lfd terminal language at startup

[简体中文](2026-11-29-lfd-terminal-language.zh.md)

Status: implemented

## Problem

The terminal interface uses English for search, evidence, and cleanup. Users need to understand why an item is view-only and what happens when they confirm cleanup.

## Decision

Ship English and Simplified Chinese together. Select the interface language once per process. A recognized `LFD_LANG` value takes priority. Otherwise, use the first non-blank value from `LC_ALL`, `LC_MESSAGES`, and `LANG`. Use English when that locale is missing or unsupported. The [tool README](../../crates/lfd/README.md#interface-language) documents the recognized values and override examples.

Keep paired messages in the Rust source where the interface and its diagnostics are defined. The compiler checks the format arguments for both languages. Use typed cleanup-selection reasons, so the eligibility check and its wording can evolve independently. Preserve query text, filesystem paths, identifiers, key names, and system-provided diagnostic details as data.

The language choice applies to presentation. The [macOS discovery and cleanup decision](2026-11-28-macos-uninstall-leftovers.md) still governs which locations to check and which items the user can move to Trash.

## Alternatives

- Add command-line language flags. That would change the interactive tool's existing no-arguments contract. An environment variable also works for one launch and can override the terminal locale.
- Read the macOS graphical language preference. Terminal sessions can have a different locale from the graphical desktop. Shell variables give the process a reproducible setting and let the caller control it.
- Load an external translation catalog. That would add resource lookup and distribution work. The initial two languages fit in the binary and use the same offline build.

## Consequences and risks

English remains the fallback for an unset or unsupported terminal locale, including Traditional Chinese. Changing the environment takes effect at the next launch. System messages can use a different language from the interface because macOS and system libraries supply their text.

Chinese characters take up two terminal columns. The native pseudoterminal checks exercise language precedence, evidence and warnings in a small window, and cleanup with isolated data.
