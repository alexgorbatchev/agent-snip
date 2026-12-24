Keep capture backends independent of the headless PNG operations. Image commands must work with no display, external programs, or system fonts.

End every recording within its time limit on success, failure and interruption, with no process, temporary file or device file left behind.

Update `skills/agent-snip/SKILL.md` and its `last_modified` timestamp alongside changes to commands, arguments, options, defaults, environment variables, output, or side effects.

Run `just check` for formatting, lint and headless tests. On Linux, use `just coverage` for the instrumented X11 and Sway sessions and `just test-bare` for the static binary. On a Mac with Screen Recording permission, `just test-macos` captures and records a background accessory window. `just test-android <serial>` records a disposable emulator.
