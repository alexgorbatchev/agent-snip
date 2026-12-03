Keep capture backends independent of the headless PNG operations. Image commands must work with no display, external programs, or system fonts.

Update `skills/agent-snip/SKILL.md` and its `last_modified` timestamp alongside changes to commands, arguments, options, defaults, environment variables, output, or side effects.

Run `just check` for formatting, lint and headless tests. On Linux, use `just coverage` for the instrumented X11 and Sway sessions and `just test-bare` for the static binary. On a Mac with Screen Recording permission, `just test-macos` captures a background accessory window.
