# HANDOFF — Toolbox Tauri port (Dec 2026)

## Goal
Port the existing Python/PySide6 "Toolbox" (`/run/media/nox/coding  pt2/Tools`) to a lightweight multiplatform Rust + Tauri v2 desktop app at `toolbox-tauri/`. Original left untouched.

## Current state

### ✅ Done
- Workspace skeleton: `Cargo.toml` (release: opt-level "s", lto, strip, panic abort), `crates/toolbox-core/`, `src-tauri/`.
- Core crate foundation: `lib.rs` (module list + `Result<T>` / `Progress<'a>` types), `config.rs`, `ffmpeg.rs` — compile and pass.
- **All 20 core modules implemented** by subagents (each owns its files only):
  - `archive`, `audioclean`, `bgremove`, `convert` (1637 lines), `crypto`, `effects` (1019 lines), `ffmpeg`, `gifmaker`, `palette`, `passwords`, `pdf` (1778 lines), `qr`, `random`, `rename`, `screencap`, `speedtest`, `stream`, `texttools`, `units`, `voice`, `youtube`.
- Icons generated via `scripts/gen_icons.py` into `src-tauri/icons/`.
- Frontend shell complete, no frontend dependency build step: `ui/index.html`, `ui/styles.css` (customizable light/dark themes), `ui/registry.js` (20 tools × 4 groups), `ui/util.js`, `ui/app.js` (routing, Ctrl+K palette, search, drag-drop, job panel, toasts).
- Pages: `ui/pages/home.js`, `media.js`, `image.js`, `data.js`, `devtools.js`, `preferences.js`, `system.js` — JavaScript syntax checks clean.
- `src-tauri/src/main.rs` (windows_subsystem attr + `toolbox_lib::run()`), `src-tauri/src/lib.rs` with command handlers covering every tool, including the cross-platform Python Runner.
- `tauri.conf.json`, `capabilities/default.json`, `build.rs`.
- `toolbox-tauri/README.md` written (build instructions, prereqs, tool list, scope notes).
- Python Runner runs a selected `.py` script with arguments and captures stdout/stderr. It uses `python3`/`python` on Linux and macOS, `py -3`/`python` on Windows, or `TOOLBOX_PYTHON` when set.
- GitHub Actions builds Windows MSI/NSIS and Linux deb/rpm/AppImage packages. Pushing a `v*` tag creates a GitHub Release and attaches all generated installers.
- GitHub repository: `https://github.com/Nyxxiedev/toolbox-tauri` (private).

### ⚠️ Test status
`cargo test -p toolbox-core`: **119 passed, 4 failed, 1 ignored** at last run. The CSV empty-cell and PDF space-encoding issues were fixed after that run; rerun to refresh this status.

Failures (all in modules converted by Agent A, likely test/expectation mismatches rather than runtime bugs — not yet investigated):
- `convert::tests::data_csv_type_inference`
- `convert::tests::document_conversions_md_html_pdf`
- `pdf::tests::html_to_pdf_decodes_entities_and_strips_tags`
- `pdf::tests::markdown_pdf_has_valid_structure`
- `pdf::tests::plain_text_pdf_wraps_and_escapes`

### 🚫 Cannot verify here
- `cargo check -p toolbox` succeeds on the Fedora machine after Tauri system dependencies were installed. A packaged `cargo tauri build` has not yet been run locally.

## Next steps (in order)

1. **Fix the 5 failing core tests.** Read `crates/toolbox-core/src/convert.rs` (data_csv_type_inference, document_conversions) and `crates/toolbox-core/src/pdf.rs` (3 tests), compare expected vs actual output, adjust implementation or tests. Run `cargo test -p toolbox-core` until green (target: 0 failed).
2. **Re-verify JS:** `node --input-type=module --check` on every `ui/*.js` and `ui/pages/*.js` (already clean once; re-run after any edits).
3. **`cargo fmt` / `cargo clippy -p toolbox-core`** for cleanup (optional).
4. **Build on target machine** with WebKitGTK/GTK dev libs installed: `cargo install tauri-cli --version "^2"`, `cargo tauri dev`, `cargo tauri build`.
5. **Top-level README note** pointing to the new project (optional).

## Key APIs to keep consistent

### Core (`toolbox-core`)
- `pub type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;`
- `pub type Progress<'a> = &'a mut dyn FnMut(f64, &str);` — fraction `0.0..=1.0`, message string.
- Long functions take `progress: Option<&mut dyn FnMut(f64, &str)>`.

### Tauri commands (in `src-tauri/src/lib.rs`)
`tool_status`, `pick_files`, `pick_folder`, `pick_save`, `open_path`, `copy_text`, `read_text_file`, `write_text_file`, `get_config`, `set_config`, `open_image`, `convert_spec`, `convert_collect_folder`, `convert_batch`, `effects_meta`, `effects_preview`, `effects_save`, `effects_batch`, `qr_make`, `bg_auto_color`, `bg_preview`, `bg_save`, `palette_extract`, `gif_images`, `gif_video`, `voice_presets`, `voice_convert`, `audioclean_targets`, `audioclean_run`, `rename_plan`, `rename_apply`, `archive_create`, `archive_list`, `archive_extract`, `text_ops`, `run_python_file`, `text_transform`, `text_replace`, `text_count`, `units_categories`, `unit_convert`, `unit_format`, `hash_algorithms`, `password_generate`, `password_passphrase`, `password_strength`, `hash_text`, `hash_file`, `checksum_verify`, `crypto_encrypt_text`, `crypto_decrypt_text`, `crypto_encrypt_file`, `crypto_decrypt_file`, `crypto_keypair`, `crypto_sign`, `crypto_verify`, `crypto_random_token`, `random_pick`, `random_shuffle`, `random_coin`, `random_dice`, `youtube_info`, `youtube_download`, `stream_default_setup`, `stream_obs_info`, `stream_build_plan`, `stream_execute`, `speedtest_run`, `capture_screen`.

Dialog plugin: `app.dialog().file().set_title().add_filter(name,&exts).pick_files(cb)` with `std::sync::mpsc::channel` + `rx.recv()`, `FilePath::into_path()`.

### Frontend (`ui/`)
- Pages export `render<Id>(root, ctx)`; registered in `app.js` `PAGES` map (already wired: home, media, image, data, system).
- `ctx` helpers: `invoke`, `call`, `toast`, `copy`, `pickFiles`, `pickFolder`, `pickSave`, `openPath`, `busy`, `onDrop`, `startJob`, `endJob`, `listen`, `go`, `isTauri`.
- Job events: backend emits `"job"` with `{id, fraction, message}`.

## Scope notes / deferrals
- Window/tab capture, live-mic Voice Changer, Helium tabs in Stream Setup: out of scope v1.
- `.tar.bz2`/`.tar.xz`: recognised but rejected ("not supported in this build"); zip/tar/tar.gz supported.
- PDF: minimal Base-14 Helvetica writer, not a full HTML/CSS renderer.
- Background Remover: colour-distance tool, not AI cut-out.
- Voice pitch shift needs ffmpeg `rubberband` filter.
- Encrypted files use `.tbx` (`TBXE1`, Argon2id key, chunked AES-256-GCM).
