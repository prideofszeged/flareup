# FlareUp handoff — 2026-12-26

[PR #7](https://github.com/prideofszeged/flareup/pull/7) is installed as `flare 1.5.0+g2407f69a`. The existing profile now indexes the Firefox Snap entry. [Draft PR #8](https://github.com/prideofszeged/flareup/pull/8) includes the [implementation plan](docs/LAUNCHER_AND_AUTOMATION_PLAN.md), [CI changes](docs/BUILD_PERFORMANCE.md) and launcher work. Check the latest PR results and the binary revision independently.

1. Run `./init.sh` and review the latest native and DEB jobs. The development package tests a fresh install and same-version reinstall. Verify any downloaded package against its checksum and the PR head.
2. On Cinnamon X11, test the shortcut, **Refresh Applications**, Firefox Snap and a user Flatpak. Check keyboard and mouse dispatch, existing preferences and application removal. A failed launch should retain the query and offer **Refresh and retry** with Ctrl+R. Record real window behavior. Repeat separately on GNOME Wayland.
3. Check existing quicklinks and trusted automation prompts, including the literal executable option. Verify calculator and extension behavior with the cached Swift runtime.
4. Continue with trigger reliability after the desktop checks. Keep the Rust toolchain pinned until the locked clipboard dependency is addressed.

Preserve uncommitted work in older clones. Keep machine-specific settings outside Git.
