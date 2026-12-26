# 618code

[![Release](https://img.shields.io/github/v/release/re-ton618/618code?label=release)](https://github.com/re-ton618/618code/releases/latest) [![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)

A desktop app that runs several coding agents at once, each in a tab, and an Android app that drives it from your phone. The agents are [OMP](https://omp.sh) and [Pi](https://pi.dev), which you install yourself. 618code starts them in your folders and shows what they do. It is written in Rust on [NSH](https://nsh.dev), without a web view.

![The desktop app: the threads of three projects at the left, and a conversation with an agent](assets/screenshots/desktop.png)

- Threads are tabs that split, tile and tear off into windows. The sidebar puts those that wait for you first.
- Profiles hold an agent, a model, its effort and what it may do without asking.
- You steer an agent while it works, queue messages for after it, or ask something on the side.
- Terminals, the folder's files, Git and the changes of the last turn are beside the conversation. Files and Git are there to look at, not to edit or commit.
- Spending limits, the usage limits of your accounts, search in all threads, speech to text, skills and MCP servers.

## Install

First install an agent on the computer, start it once in a terminal and sign in there. 618code uses its accounts and settings, and has no sign-in of its own.

| Agent | Linux | Windows (PowerShell) |
| --- | --- | --- |
| [OMP](https://omp.sh) | `curl -fsSL https://omp.sh/install \| sh` | `irm https://omp.sh/install.ps1 \| iex` |
| [Pi](https://pi.dev) | `curl -fsSL https://pi.dev/install.sh \| sh` | `irm https://pi.dev/install.ps1 \| iex` |

One is enough. With OMP there is more: Pi never asks before it does something, so its threads have full access, and speech, Capri (an assistant you ask aloud about your threads) and the page for skills and MCP servers are OMP's. Git has to be installed for what the app shows of it.

All files are on the [release page](https://github.com/re-ton618/618code/releases/latest), with their SHA-256 in `SHA256SUMS.txt`.

### Linux

64-bit x86, with GTK 4.14 and glibc 2.39 or newer: Ubuntu 24.04, Debian 13, or a current Fedora, openSUSE or Arch.

```sh
curl -fsSL https://raw.githubusercontent.com/re-ton618/618code/main/scripts/install-linux.sh | sh
```

This installs for your user, without root: the app in `~/.local/opt/618code`, the command `618code` in `~/.local/bin`, and an entry in your launcher. To remove it and keep its data, which is in `~/.local/share/com.code618.app`:

```sh
curl -fsSL https://raw.githubusercontent.com/re-ton618/618code/main/scripts/install-linux.sh | sh -s -- --uninstall
```

Or take a package: `sudo apt install ./618code-*-linux-amd64.deb`, or `sudo dnf install ./618code-*-linux-x86_64.rpm`. The `.tar.gz` runs from any folder.

### Windows

64-bit, Windows 10 1809 or newer. `618code-setup.exe` installs for your user, without an administrator. The `.zip` runs from any folder you can write to. The app is not code-signed, so SmartScreen warns at the first start: choose **More info**, then **Run anyway**.

### Android

Android 8 or newer, 64-bit ARM. Open `618code-*-android-aarch64.apk` on the phone, and let your browser install apps when Android asks. The app does nothing by itself: it drives 618code on your computer, which has to be running.

### Updates

The app updates itself. It looks for a newer version every hour, downloads it while you work, and is that version the next time it starts, or at once with **Restart now**. In Settings, About you can have it ask first, or not look at all. The Android app tells you of a newer version and installs it when you say so. An update has to be signed with this project's key to be installed.

A `.deb` or `.rpm` is not replaced by the app, which only tells you of a newer version: install that as you did the first.

## Pair a phone

<img src="assets/screenshots/phone.png" width="300" align="right" alt="The Android app: threads that need an answer, that finished and that work">

1. On the computer, press the phone at the top right of the window. It shows a code.
2. On the phone, open 618code and press **Scan the code**.

A code works once and for ten minutes. In place of scanning it you can copy it and paste it on the phone.

A paired phone can do everything your threads may do on the computer. Settings, Phone lists the paired phones, removes them, and turns the access off.

On the phone you read and answer threads, allow or deny what they ask, and begin new ones. Terminals, files and Git are on the computer only.

<br clear="right">

## What it sends, and where

- **What you tell an agent** goes to OMP or Pi on your computer, and from there to the model provider you chose, as it does from a terminal. 618code itself talks to no provider and needs no account.
- **Between phone and computer** the connection is encrypted from one to the other. It is direct where the network lets it be. Where it does not, the public relays of [iroh](https://www.iroh.computer) pass the encrypted data on. iroh's servers also learn at which address the computer is, so that the phone finds it. You can name a relay of your own in Settings. While no phone is paired and no code is shown, none of this is on the network.
- **The check for updates** asks GitHub for the newest release of this repository, which tells GitHub your IP address.

There is no telemetry. Threads, settings and usage figures stay on your computer.

## The `618code` command

On Linux, `618code` in a terminal asks the app that is running: `618code list` tells how your threads are, `618code send` writes to one. `618code --help` has all of it.

## Build from source

You need Rust 1.97 or newer. On Linux also GTK 4.14 with its headers (`libgtk-4-dev`, `gtk4-devel` or `gtk4`) and `pkg-config`.

```sh
git clone https://github.com/re-ton618/618code
cd 618code
cargo run --release
cargo test
```

Packages, as releases have them, are made by the `nsh` command of [NSH](https://nsh.dev) 0.11: `nsh package --target linux`, `windows` or `android --abi arm64-v8a`. For Android it needs the SDK with platform 36, the NDK and a JDK. How a release is made is at the top of [.github/workflows/release.yml](.github/workflows/release.yml).

## License

[GPL-3.0](LICENSE). The Android app has the QR reader of [ZXing](https://github.com/zxing/zxing) in it, under the [Apache License 2.0](android/LICENSE-ZXING).
