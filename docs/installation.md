# Installation

## :beer: Homebrew (macOS & Linux)

```bash
brew install nicholaswilde/homebrew-tap/relwatch
```

## :package: Debian / Ubuntu (APT)

Add the [`nicholaswilde/apt`](https://nicholaswilde.io/apt) repository and install:

```bash
sudo apt update && sudo apt install relwatch
```

## :icecream: Scoop (Windows)

```powershell
scoop bucket add nicholaswilde https://github.com/nicholaswilde/scoop-bucket
scoop install nicholaswilde/relwatch
```

## :crab: Cargo (From Source)

```bash
cargo install --git https://github.com/nicholaswilde/relwatch
```

## :gear: Shell Completions & Man Page

Generate completions or the UNIX roff manual page directly from the binary:

```bash
relwatch completions bash > ~/.local/share/bash-completion/completions/relwatch
relwatch completions zsh > "${fpath[1]}/_relwatch"
relwatch completions fish > ~/.config/fish/completions/relwatch.fish
relwatch man > /usr/local/share/man/man1/relwatch.1
```

## :arrows_counterclockwise: Self-Update

Check for or install new releases directly from GitHub:

```bash
relwatch update --check
relwatch update --yes
```
