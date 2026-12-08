# Todizzy

A tiny menu-bar notepad for macOS. Click the icon, type, click away.

Built with pure Rust + AppKit — no Electron, no webview. ~1.1 MB universal binary.

---

## Features

- **Lives in your menu bar** — one click to open, Esc Esc to close
- **Multiple notes** — swipe or use ‹ › to flip between pages
- **Vim & Helix keybindings** — or turn them off and just type
- **Live markdown** — headings, bold, italic, inline code, blockquotes, strikethrough
- **Git sync** — pull on open, push on close (optional)
- **Plain `.txt` files** — no lock-in, stored in `~/Library/Application Support/todizzy/`

## Requirements

macOS 13+ · Apple Silicon & Intel

## Install

```bash
curl -fsSL https://cullen-b.github.io/todizzy/install.sh | bash
```

This puts `Todizzy.app` in `/Applications` and opens it, without a Gatekeeper prompt. 🗒 appears in your menu bar and a welcome note opens.

Or download `Todizzy.zip` from the [releases page](https://github.com/cullen-b/todizzy/releases/latest) and drag `Todizzy.app` to `/Applications`. The app isn't notarized, so macOS blocks the first launch: open **System Settings → Privacy & Security** and click **Open Anyway**.

## Build from source

```bash
git clone https://github.com/cullen-b/todizzy.git
cd todizzy
make bundle   # builds Todizzy.app at target/release/Todizzy.app
make run      # build + open
```

```bash
cargo test    # run pure-Rust unit tests (no macOS required)
```

Set `TODIZZY_DATA_DIR=/tmp/todizzy-dev` to use a separate data directory during development.

## Git sync setup

1. Create a **private** repo on GitHub (an empty one is fine).
2. Right-click 🗒 → **Settings**, paste the repo (`you/notes` or its URL), and click **Connect**.
3. On your other Macs, do the same. They pull your notes, and any notes already on that Mac are added as extra pages.

Todizzy pulls when you open it and pushes when you close it. If something goes wrong, Settings shows the last sync error.

Signing in: Todizzy uses your existing git credentials (SSH keys, the macOS keychain, or the GitHub CLI if you're logged in). If none of those work, Settings asks for a token. Click **Get token…**, create it, paste it into **Token**, and Connect again. The token is stored in your macOS keychain.

## License

MIT — see [LICENSE](LICENSE)
