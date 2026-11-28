# Installation

`relwatch` is distributed as a prebuilt Rust binary via Homebrew, APT, Scoop, and GitHub Releases, or can be compiled from source with Cargo.

## :beer: Homebrew (macOS / Linux)

Install `relwatch` via [Homebrew](https://brew.sh/) using [`nicholaswilde/homebrew-tap`](https://github.com/nicholaswilde/homebrew-tap):

```bash
brew install nicholaswilde/homebrew-tap/relwatch
```

Or tap the repository first:

```bash
brew tap nicholaswilde/homebrew-tap
brew install relwatch
```

## :package: APT (Debian / Ubuntu)

Install `.deb` packages (`amd64`, `arm64`, `armhf`, `armel`) from the [`nicholaswilde/apt`](https://github.com/nicholaswilde/apt) repository ([nicholaswilde.io/apt](https://nicholaswilde.io/apt)), which bundles the binary, man page, and shell completions:

### 1. Add Repository Signing Key

```bash
sudo install -m 0755 -d /etc/apt/keyrings
curl -fsSL https://nicholaswilde.io/apt/public.key | sudo gpg --dearmor -o /etc/apt/keyrings/nicholaswilde-apt.gpg
sudo chmod a+r /etc/apt/keyrings/nicholaswilde-apt.gpg
```

### 2. Add APT Source

=== "Deb822 (Debian 12+ / Ubuntu 22.04+)"

    ```bash
    sudo tee /etc/apt/sources.list.d/nicholaswilde.sources << 'EOF'
    Types: deb
    URIs: https://nicholaswilde.io/apt
    Suites: stable
    Components: main
    Signed-By: /etc/apt/keyrings/nicholaswilde-apt.gpg
    EOF
    ```

=== "Traditional One-Line (`.list`)"

    ```bash
    echo "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/nicholaswilde-apt.gpg] https://nicholaswilde.io/apt stable main" | sudo tee /etc/apt/sources.list.d/nicholaswilde-apt.list
    ```

### 3. Update & Install

```bash
sudo apt update
sudo apt install relwatch
```

## :icecream: Scoop (Windows)

Install `relwatch` via [Scoop](https://scoop.sh/) using [`nicholaswilde/scoop-bucket`](https://github.com/nicholaswilde/scoop-bucket):

```powershell
scoop bucket add nicholaswilde https://github.com/nicholaswilde/scoop-bucket
scoop install nicholaswilde/relwatch
```

## :inbox_tray: GitHub Releases & Self-Update

Download prebuilt archives (`.tar.gz`, `.zip`) and `.deb` packages for Linux, macOS, and Windows from the [GitHub Releases](https://github.com/nicholaswilde/relwatch/releases) page.

Update `relwatch` in-place directly from `nicholaswilde/relwatch` GitHub releases (`self-update` is available as an alias for `update`):

```bash
# Check if a newer release is available without installing:
relwatch update --check

# Update interactively to the latest release:
relwatch update

# Update without confirmation prompt:
relwatch update --yes

# Install a specific release version or tag:
relwatch update --version 0.1.0 --yes
```

## :crab: Build or Install from Source

### Prerequisites

- [Rust toolchain](https://rustup.rs/) (1.88+)
- [Task](https://taskfile.dev/) (optional, recommended)

### Install or Build Locally

```bash title="Install with Cargo"
cargo install --git https://github.com/nicholaswilde/relwatch
```

```bash title="Build locally"
git clone https://github.com/nicholaswilde/relwatch.git
cd relwatch
task build:local
# Or directly with Cargo:
cargo build --release
```

The compiled binary will be placed at `target/release/relwatch`.

## :books: Shell Completions

Generate shell completion scripts for Bash, Zsh, Fish, PowerShell, and Elvish via `clap_complete`:

=== "Bash"

    ```bash
    # Add to ~/.bashrc for interactive sessions:
    eval "$(relwatch completions bash)"

    # Or install to standard completion directory:
    relwatch completions bash > ~/.local/share/bash-completion/completions/relwatch
    ```

=== "Zsh"

    ```bash
    # Add to ~/.zshrc (after compinit):
    source <(relwatch completions zsh)

    # Or save to your fpath directory:
    relwatch completions zsh > ~/.zfunc/_relwatch
    # (Ensure fpath includes ~/.zfunc and autoload -Uz compinit && compinit is called)
    ```

=== "Fish"

    ```fish
    # Save to standard fish completion directory:
    relwatch completions fish > ~/.config/fish/completions/relwatch.fish

    # Or load directly in current session:
    relwatch completions fish | source
    ```

=== "PowerShell"

    ```powershell
    # Append to your PowerShell profile:
    relwatch completions powershell >> $PROFILE

    # Or load into active session:
    relwatch completions powershell | Out-String | Invoke-Expression
    ```

=== "Elvish"

    ```elvish
    # Append to your Elvish rc:
    relwatch completions elvish >> ~/.elvish/rc.elv

    # Or load into active session:
    eval (relwatch completions elvish | slurp)
    ```

Pre-generated completion scripts are also available in the [`completions/`](https://github.com/nicholaswilde/relwatch/tree/main/completions) folder.

## :page_facing_up: Man Page

Generate or view the UNIX man page:

```bash
# Generate man page
task man
# Or with binary
relwatch man > assets/relwatch.1

# Preview formatted man page
man -l assets/relwatch.1
```
