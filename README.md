# gx (v0.9.8)

**gx** is a self-formatting game and native port catalog, backup, and deployment app for **Android (`GxMesh`)**, **Meta Quest 3S (`GxQuest`)**, **Linux / Chromebook**, **Windows**, and **Termux ARM64**.

It helps you organize your own game files, pair them with native community ports, convert disc formats in-process (`.rvz` to `.iso`), keep rolling save backups, check file integrity, and optionally sync with your own Google Drive account. Everything works locally on your device with no required remote server or AI account.

## Important Notice

`gx` does **not** host, distribute, or include any ROMs, ISOs, console firmware, BIOS/NAND dumps, decryption keys, or bundled copyrighted game artwork.

- Users must supply their own legally obtained files and credentials.
- Runtime artwork and metadata are fetched on demand from external sources rather than bundled in this repository.

## Build Targets

| Target | Triple | Output |
| :--- | :--- | :--- |
| Windows Desktop | `x86_64-pc-windows-gnu` | `dist/v0.9.8/gx.exe` |
| Linux / Chromebook | `x86_64-unknown-linux-gnu` | `dist/v0.9.8/gx-linux-x86_64` |
| Android Phone APK | `aarch64-linux-android` | `dist/v0.9.8/GxMesh-v0.9.8.apk` |
| Meta Quest 3S APK | `aarch64-linux-android` | `dist/v0.9.8/GxQuest-v0.9.8.apk` |
| Termux / Android CLI | `aarch64-linux-android` | `dist/v0.9.8/gx-android-aarch64` |

## Quick Checks & Build

```bash
cargo test --workspace
python3 -m unittest discover -s tests -v
python3 scripts/audit_secrets.py .
bash scripts/build_matrix.sh
```

## License

Dual-licensed under **MIT OR Apache-2.0** (matching `Cargo.toml`). See `LICENSE-MIT` for the MIT License text.
