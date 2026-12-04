
use builtin;
use str;

set edit:completion:arg-completer[relwatch] = {|@words|
    fn spaces {|n|
        builtin:repeat $n ' ' | str:join ''
    }
    fn cand {|text desc|
        edit:complex-candidate $text &display=$text' '(spaces (- 14 (wcswidth $text)))$desc
    }
    var command = 'relwatch'
    for word $words[1..-1] {
        if (str:has-prefix $word '-') {
            break
        }
        set command = $command';'$word
    }
    var completions = [
        &'relwatch'= {
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --cache-ttl 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand --fail-on-error 'Exit with code 3 when any target probe or upstream lookup errors'
            cand --include-prereleases 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
            cand --no-cache 'Bypass and disable the local upstream metadata disk cache'
            cand -h 'Print help (see more with ''--help'')'
            cand --help 'Print help (see more with ''--help'')'
            cand -V 'Print version'
            cand --version 'Print version'
            cand check 'Check installed vs upstream versions for configured targets'
            cand upgrade 'Check targets and run configured upgrade_cmd for outdated targets'
            cand notify 'Fetch GitHub release notifications and compare against installed targets'
            cand compose 'Scan Docker Compose files for floating tags and check upstream OCI tags'
            cand list 'List configured targets without executing probes or network calls'
            cand init 'Write a starter .relwatch.toml in the current directory'
            cand doctor 'Check token resolution, config schema, and external probe dependencies'
            cand completions 'Generate shell completions to stdout'
            cand man 'Generate UNIX roff man page to stdout'
            cand update 'Self-update relwatch from GitHub Releases'
            cand self-update 'Self-update relwatch from GitHub Releases'
            cand help 'Print this message or the help of the given subcommand(s)'
        }
        &'relwatch;check'= {
            cand -g 'Filter targets by group name'
            cand --group 'Filter targets by group name'
            cand --node 'Filter targets by Proxmox node name'
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --cache-ttl 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand --fail-on-error 'Exit with code 3 when any target probe or upstream lookup errors'
            cand --include-prereleases 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
            cand --no-cache 'Bypass and disable the local upstream metadata disk cache'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;upgrade'= {
            cand -g 'Filter targets by group name'
            cand --group 'Filter targets by group name'
            cand --node 'Filter targets by Proxmox node name'
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --cache-ttl 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)'
            cand --dry-run 'Print upgrade commands that would run without executing them'
            cand -y 'Skip interactive confirmation prompts before executing upgrade commands'
            cand --yes 'Skip interactive confirmation prompts before executing upgrade commands'
            cand --verify 'Re-probe upgraded targets and verify installed version matches upstream'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand --fail-on-error 'Exit with code 3 when any target probe or upstream lookup errors'
            cand --include-prereleases 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
            cand --no-cache 'Bypass and disable the local upstream metadata disk cache'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;notify'= {
            cand -g 'Filter matched targets by group name'
            cand --group 'Filter matched targets by group name'
            cand --scan-compose 'Additional Docker Compose paths to scan for matching GHCR release notifications'
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --cache-ttl 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)'
            cand -a 'Include already-read notifications instead of only unread notifications'
            cand --all 'Include already-read notifications instead of only unread notifications'
            cand --mark-read 'Mark matched GitHub notifications as read only when target is up-to-date or ahead'
            cand --mark-read-all 'Mark all matched GitHub notifications as read unconditionally (including outdated or errored)'
            cand --discover-local 'Discover and compare locally installed tools on $PATH or `uv tool list` matching release notifications'
            cand --upgrade 'Execute upgrade commands for outdated matched targets'
            cand --dry-run 'Print upgrade commands that would run without executing them (requires --upgrade)'
            cand -y 'Skip interactive confirmation prompts before executing upgrade commands'
            cand --yes 'Skip interactive confirmation prompts before executing upgrade commands'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand --fail-on-error 'Exit with code 3 when any target probe or upstream lookup errors'
            cand --include-prereleases 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
            cand --no-cache 'Bypass and disable the local upstream metadata disk cache'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;compose'= {
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --cache-ttl 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)'
            cand --ignore-floating 'Do not flag floating tags as outdated/failing'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand --fail-on-error 'Exit with code 3 when any target probe or upstream lookup errors'
            cand --include-prereleases 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
            cand --no-cache 'Bypass and disable the local upstream metadata disk cache'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;list'= {
            cand -g 'Filter targets by group name'
            cand --group 'Filter targets by group name'
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --cache-ttl 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand --fail-on-error 'Exit with code 3 when any target probe or upstream lookup errors'
            cand --include-prereleases 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
            cand --no-cache 'Bypass and disable the local upstream metadata disk cache'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;init'= {
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --cache-ttl 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)'
            cand -f 'Overwrite an existing .relwatch.toml file'
            cand --force 'Overwrite an existing .relwatch.toml file'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand --fail-on-error 'Exit with code 3 when any target probe or upstream lookup errors'
            cand --include-prereleases 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
            cand --no-cache 'Bypass and disable the local upstream metadata disk cache'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;doctor'= {
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --cache-ttl 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand --fail-on-error 'Exit with code 3 when any target probe or upstream lookup errors'
            cand --include-prereleases 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
            cand --no-cache 'Bypass and disable the local upstream metadata disk cache'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;completions'= {
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --cache-ttl 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand --fail-on-error 'Exit with code 3 when any target probe or upstream lookup errors'
            cand --include-prereleases 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
            cand --no-cache 'Bypass and disable the local upstream metadata disk cache'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;man'= {
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --cache-ttl 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand --fail-on-error 'Exit with code 3 when any target probe or upstream lookup errors'
            cand --include-prereleases 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
            cand --no-cache 'Bypass and disable the local upstream metadata disk cache'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;update'= {
            cand --version 'Install a specific release version (e.g. 0.2.0)'
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --cache-ttl 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)'
            cand --check 'Check if an update is available without installing it'
            cand -y 'Skip confirmation prompt'
            cand --yes 'Skip confirmation prompt'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand --fail-on-error 'Exit with code 3 when any target probe or upstream lookup errors'
            cand --include-prereleases 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
            cand --no-cache 'Bypass and disable the local upstream metadata disk cache'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;self-update'= {
            cand --version 'Install a specific release version (e.g. 0.2.0)'
            cand -C 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand --config 'Path to explicit configuration file (overrides project-local and user global configs)'
            cand -o 'Output format'
            cand --output 'Output format'
            cand --token 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)'
            cand --concurrency 'Maximum number of concurrent probes and upstream lookups'
            cand --timeout 'Per-target probe and HTTP timeout in seconds'
            cand --cache-ttl 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)'
            cand --check 'Check if an update is available without installing it'
            cand -y 'Skip confirmation prompt'
            cand --yes 'Skip confirmation prompt'
            cand --outdated-only 'Show only targets that are outdated, floating, or errored'
            cand --fail-on-outdated 'Exit with code 2 when outdated targets or floating compose tags are found'
            cand --fail-on-error 'Exit with code 3 when any target probe or upstream lookup errors'
            cand --include-prereleases 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
            cand --no-cache 'Bypass and disable the local upstream metadata disk cache'
            cand -h 'Print help'
            cand --help 'Print help'
        }
        &'relwatch;help'= {
            cand check 'Check installed vs upstream versions for configured targets'
            cand upgrade 'Check targets and run configured upgrade_cmd for outdated targets'
            cand notify 'Fetch GitHub release notifications and compare against installed targets'
            cand compose 'Scan Docker Compose files for floating tags and check upstream OCI tags'
            cand list 'List configured targets without executing probes or network calls'
            cand init 'Write a starter .relwatch.toml in the current directory'
            cand doctor 'Check token resolution, config schema, and external probe dependencies'
            cand completions 'Generate shell completions to stdout'
            cand man 'Generate UNIX roff man page to stdout'
            cand update 'Self-update relwatch from GitHub Releases'
            cand help 'Print this message or the help of the given subcommand(s)'
        }
        &'relwatch;help;check'= {
        }
        &'relwatch;help;upgrade'= {
        }
        &'relwatch;help;notify'= {
        }
        &'relwatch;help;compose'= {
        }
        &'relwatch;help;list'= {
        }
        &'relwatch;help;init'= {
        }
        &'relwatch;help;doctor'= {
        }
        &'relwatch;help;completions'= {
        }
        &'relwatch;help;man'= {
        }
        &'relwatch;help;update'= {
        }
        &'relwatch;help;help'= {
        }
    ]
    $completions[$command]
}
