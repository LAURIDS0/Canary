<div align="center">

<img src="src/icons/logo.png" alt="Canary logo" width="160" />

# Canary

**A tiny, dependency-free Windows app written in Rust.**

![Rust](https://img.shields.io/badge/Rust-2024_edition-orange?logo=rust&logoColor=white)
![Platform](https://img.shields.io/badge/platform-Windows-0078D6?logo=windows&logoColor=white)
![Dependencies](https://img.shields.io/badge/dependencies-0-brightgreen)

</div>

---

## ✨ About

Canary greets you with a native Windows dialog — built directly on the Win32 API (`MessageBoxW` from `user32`), with no external crates at all.

## 🚀 Getting started

### Requirements

- Windows
- [Rust](https://www.rust-lang.org/tools/install) (edition 2024, Rust 1.85+)

### Build & run

```sh
git clone https://github.com/LAURIDS0/Canary.git
cd Canary
cargo run --release
```

The compiled binary ends up in `target/release/Canary.exe`.

## 📁 Project structure

```
Canary/
├── Cargo.toml
└── src/
    ├── main.rs        # Entry point – shows the Windows dialog
    └── icons/
        └── logo.png   # Canary logo
```

<div align="center">

Made with 🐤 and Rust

</div>
