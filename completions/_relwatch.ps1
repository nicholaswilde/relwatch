
using namespace System.Management.Automation
using namespace System.Management.Automation.Language

Register-ArgumentCompleter -Native -CommandName 'relwatch' -ScriptBlock {
    param($wordToComplete, $commandAst, $cursorPosition)

    $commandElements = $commandAst.CommandElements
    $command = @(
        'relwatch'
        for ($i = 1; $i -lt $commandElements.Count; $i++) {
            $element = $commandElements[$i]
            if ($element -isnot [StringConstantExpressionAst] -or
                $element.StringConstantType -ne [StringConstantType]::BareWord -or
                $element.Value.StartsWith('-') -or
                $element.Value -eq $wordToComplete) {
                break
        }
        $element.Value
    }) -join ';'

    $completions = @(switch ($command) {
        'relwatch' {
            [CompletionResult]::new('-C', '-C ', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('--config', '--config', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('-o', '-o', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--output', '--output', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--token', '--token', [CompletionResultType]::ParameterName, 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)')
            [CompletionResult]::new('--concurrency', '--concurrency', [CompletionResultType]::ParameterName, 'Maximum number of concurrent probes and upstream lookups')
            [CompletionResult]::new('--timeout', '--timeout', [CompletionResultType]::ParameterName, 'Per-target probe and HTTP timeout in seconds')
            [CompletionResult]::new('--cache-ttl', '--cache-ttl', [CompletionResultType]::ParameterName, 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)')
            [CompletionResult]::new('--outdated-only', '--outdated-only', [CompletionResultType]::ParameterName, 'Show only targets that are outdated, floating, or errored')
            [CompletionResult]::new('--fail-on-outdated', '--fail-on-outdated', [CompletionResultType]::ParameterName, 'Exit with code 2 when outdated targets or floating compose tags are found')
            [CompletionResult]::new('--fail-on-error', '--fail-on-error', [CompletionResultType]::ParameterName, 'Exit with code 3 when any target probe or upstream lookup errors')
            [CompletionResult]::new('--include-prereleases', '--include-prereleases', [CompletionResultType]::ParameterName, 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)')
            [CompletionResult]::new('--no-cache', '--no-cache', [CompletionResultType]::ParameterName, 'Bypass and disable the local upstream metadata disk cache')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help (see more with ''--help'')')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help (see more with ''--help'')')
            [CompletionResult]::new('-V', '-V ', [CompletionResultType]::ParameterName, 'Print version')
            [CompletionResult]::new('--version', '--version', [CompletionResultType]::ParameterName, 'Print version')
            [CompletionResult]::new('check', 'check', [CompletionResultType]::ParameterValue, 'Check installed vs upstream versions for configured targets')
            [CompletionResult]::new('upgrade', 'upgrade', [CompletionResultType]::ParameterValue, 'Check targets and run configured upgrade_cmd for outdated targets')
            [CompletionResult]::new('notify', 'notify', [CompletionResultType]::ParameterValue, 'Fetch GitHub release notifications and compare against installed targets')
            [CompletionResult]::new('compose', 'compose', [CompletionResultType]::ParameterValue, 'Scan Docker Compose files for floating tags and check upstream OCI tags')
            [CompletionResult]::new('list', 'list', [CompletionResultType]::ParameterValue, 'List configured targets without executing probes or network calls')
            [CompletionResult]::new('init', 'init', [CompletionResultType]::ParameterValue, 'Write a starter .relwatch.toml in the current directory')
            [CompletionResult]::new('doctor', 'doctor', [CompletionResultType]::ParameterValue, 'Check token resolution, config schema, and external probe dependencies')
            [CompletionResult]::new('completions', 'completions', [CompletionResultType]::ParameterValue, 'Generate shell completions to stdout')
            [CompletionResult]::new('man', 'man', [CompletionResultType]::ParameterValue, 'Generate UNIX roff man page to stdout')
            [CompletionResult]::new('update', 'update', [CompletionResultType]::ParameterValue, 'Self-update relwatch from GitHub Releases')
            [CompletionResult]::new('self-update', 'self-update', [CompletionResultType]::ParameterValue, 'Self-update relwatch from GitHub Releases')
            [CompletionResult]::new('help', 'help', [CompletionResultType]::ParameterValue, 'Print this message or the help of the given subcommand(s)')
            break
        }
        'relwatch;check' {
            [CompletionResult]::new('-g', '-g', [CompletionResultType]::ParameterName, 'Filter targets by group name')
            [CompletionResult]::new('--group', '--group', [CompletionResultType]::ParameterName, 'Filter targets by group name')
            [CompletionResult]::new('--node', '--node', [CompletionResultType]::ParameterName, 'Filter targets by Proxmox node name')
            [CompletionResult]::new('-C', '-C ', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('--config', '--config', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('-o', '-o', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--output', '--output', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--token', '--token', [CompletionResultType]::ParameterName, 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)')
            [CompletionResult]::new('--concurrency', '--concurrency', [CompletionResultType]::ParameterName, 'Maximum number of concurrent probes and upstream lookups')
            [CompletionResult]::new('--timeout', '--timeout', [CompletionResultType]::ParameterName, 'Per-target probe and HTTP timeout in seconds')
            [CompletionResult]::new('--cache-ttl', '--cache-ttl', [CompletionResultType]::ParameterName, 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)')
            [CompletionResult]::new('--outdated-only', '--outdated-only', [CompletionResultType]::ParameterName, 'Show only targets that are outdated, floating, or errored')
            [CompletionResult]::new('--fail-on-outdated', '--fail-on-outdated', [CompletionResultType]::ParameterName, 'Exit with code 2 when outdated targets or floating compose tags are found')
            [CompletionResult]::new('--fail-on-error', '--fail-on-error', [CompletionResultType]::ParameterName, 'Exit with code 3 when any target probe or upstream lookup errors')
            [CompletionResult]::new('--include-prereleases', '--include-prereleases', [CompletionResultType]::ParameterName, 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)')
            [CompletionResult]::new('--no-cache', '--no-cache', [CompletionResultType]::ParameterName, 'Bypass and disable the local upstream metadata disk cache')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'relwatch;upgrade' {
            [CompletionResult]::new('-g', '-g', [CompletionResultType]::ParameterName, 'Filter targets by group name')
            [CompletionResult]::new('--group', '--group', [CompletionResultType]::ParameterName, 'Filter targets by group name')
            [CompletionResult]::new('--node', '--node', [CompletionResultType]::ParameterName, 'Filter targets by Proxmox node name')
            [CompletionResult]::new('-C', '-C ', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('--config', '--config', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('-o', '-o', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--output', '--output', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--token', '--token', [CompletionResultType]::ParameterName, 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)')
            [CompletionResult]::new('--concurrency', '--concurrency', [CompletionResultType]::ParameterName, 'Maximum number of concurrent probes and upstream lookups')
            [CompletionResult]::new('--timeout', '--timeout', [CompletionResultType]::ParameterName, 'Per-target probe and HTTP timeout in seconds')
            [CompletionResult]::new('--cache-ttl', '--cache-ttl', [CompletionResultType]::ParameterName, 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)')
            [CompletionResult]::new('--dry-run', '--dry-run', [CompletionResultType]::ParameterName, 'Print upgrade commands that would run without executing them')
            [CompletionResult]::new('-y', '-y', [CompletionResultType]::ParameterName, 'Skip interactive confirmation prompts before executing upgrade commands')
            [CompletionResult]::new('--yes', '--yes', [CompletionResultType]::ParameterName, 'Skip interactive confirmation prompts before executing upgrade commands')
            [CompletionResult]::new('--verify', '--verify', [CompletionResultType]::ParameterName, 'Re-probe upgraded targets and verify installed version matches upstream')
            [CompletionResult]::new('--outdated-only', '--outdated-only', [CompletionResultType]::ParameterName, 'Show only targets that are outdated, floating, or errored')
            [CompletionResult]::new('--fail-on-outdated', '--fail-on-outdated', [CompletionResultType]::ParameterName, 'Exit with code 2 when outdated targets or floating compose tags are found')
            [CompletionResult]::new('--fail-on-error', '--fail-on-error', [CompletionResultType]::ParameterName, 'Exit with code 3 when any target probe or upstream lookup errors')
            [CompletionResult]::new('--include-prereleases', '--include-prereleases', [CompletionResultType]::ParameterName, 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)')
            [CompletionResult]::new('--no-cache', '--no-cache', [CompletionResultType]::ParameterName, 'Bypass and disable the local upstream metadata disk cache')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'relwatch;notify' {
            [CompletionResult]::new('-g', '-g', [CompletionResultType]::ParameterName, 'Filter matched targets by group name')
            [CompletionResult]::new('--group', '--group', [CompletionResultType]::ParameterName, 'Filter matched targets by group name')
            [CompletionResult]::new('--scan-compose', '--scan-compose', [CompletionResultType]::ParameterName, 'Additional Docker Compose paths to scan for matching GHCR release notifications')
            [CompletionResult]::new('-C', '-C ', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('--config', '--config', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('-o', '-o', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--output', '--output', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--token', '--token', [CompletionResultType]::ParameterName, 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)')
            [CompletionResult]::new('--concurrency', '--concurrency', [CompletionResultType]::ParameterName, 'Maximum number of concurrent probes and upstream lookups')
            [CompletionResult]::new('--timeout', '--timeout', [CompletionResultType]::ParameterName, 'Per-target probe and HTTP timeout in seconds')
            [CompletionResult]::new('--cache-ttl', '--cache-ttl', [CompletionResultType]::ParameterName, 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)')
            [CompletionResult]::new('-a', '-a', [CompletionResultType]::ParameterName, 'Include already-read notifications instead of only unread notifications')
            [CompletionResult]::new('--all', '--all', [CompletionResultType]::ParameterName, 'Include already-read notifications instead of only unread notifications')
            [CompletionResult]::new('--mark-read', '--mark-read', [CompletionResultType]::ParameterName, 'Mark matched GitHub notifications as read only when target is up-to-date or ahead')
            [CompletionResult]::new('--mark-read-all', '--mark-read-all', [CompletionResultType]::ParameterName, 'Mark all matched GitHub notifications as read unconditionally (including outdated or errored)')
            [CompletionResult]::new('--discover-local', '--discover-local', [CompletionResultType]::ParameterName, 'Discover and compare locally installed tools on $PATH or `uv tool list` matching release notifications')
            [CompletionResult]::new('--upgrade', '--upgrade', [CompletionResultType]::ParameterName, 'Execute upgrade commands for outdated matched targets')
            [CompletionResult]::new('--dry-run', '--dry-run', [CompletionResultType]::ParameterName, 'Print upgrade commands that would run without executing them (requires --upgrade)')
            [CompletionResult]::new('-y', '-y', [CompletionResultType]::ParameterName, 'Skip interactive confirmation prompts before executing upgrade commands')
            [CompletionResult]::new('--yes', '--yes', [CompletionResultType]::ParameterName, 'Skip interactive confirmation prompts before executing upgrade commands')
            [CompletionResult]::new('--outdated-only', '--outdated-only', [CompletionResultType]::ParameterName, 'Show only targets that are outdated, floating, or errored')
            [CompletionResult]::new('--fail-on-outdated', '--fail-on-outdated', [CompletionResultType]::ParameterName, 'Exit with code 2 when outdated targets or floating compose tags are found')
            [CompletionResult]::new('--fail-on-error', '--fail-on-error', [CompletionResultType]::ParameterName, 'Exit with code 3 when any target probe or upstream lookup errors')
            [CompletionResult]::new('--include-prereleases', '--include-prereleases', [CompletionResultType]::ParameterName, 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)')
            [CompletionResult]::new('--no-cache', '--no-cache', [CompletionResultType]::ParameterName, 'Bypass and disable the local upstream metadata disk cache')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'relwatch;compose' {
            [CompletionResult]::new('-C', '-C ', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('--config', '--config', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('-o', '-o', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--output', '--output', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--token', '--token', [CompletionResultType]::ParameterName, 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)')
            [CompletionResult]::new('--concurrency', '--concurrency', [CompletionResultType]::ParameterName, 'Maximum number of concurrent probes and upstream lookups')
            [CompletionResult]::new('--timeout', '--timeout', [CompletionResultType]::ParameterName, 'Per-target probe and HTTP timeout in seconds')
            [CompletionResult]::new('--cache-ttl', '--cache-ttl', [CompletionResultType]::ParameterName, 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)')
            [CompletionResult]::new('--ignore-floating', '--ignore-floating', [CompletionResultType]::ParameterName, 'Do not flag floating tags as outdated/failing')
            [CompletionResult]::new('--outdated-only', '--outdated-only', [CompletionResultType]::ParameterName, 'Show only targets that are outdated, floating, or errored')
            [CompletionResult]::new('--fail-on-outdated', '--fail-on-outdated', [CompletionResultType]::ParameterName, 'Exit with code 2 when outdated targets or floating compose tags are found')
            [CompletionResult]::new('--fail-on-error', '--fail-on-error', [CompletionResultType]::ParameterName, 'Exit with code 3 when any target probe or upstream lookup errors')
            [CompletionResult]::new('--include-prereleases', '--include-prereleases', [CompletionResultType]::ParameterName, 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)')
            [CompletionResult]::new('--no-cache', '--no-cache', [CompletionResultType]::ParameterName, 'Bypass and disable the local upstream metadata disk cache')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'relwatch;list' {
            [CompletionResult]::new('-g', '-g', [CompletionResultType]::ParameterName, 'Filter targets by group name')
            [CompletionResult]::new('--group', '--group', [CompletionResultType]::ParameterName, 'Filter targets by group name')
            [CompletionResult]::new('-C', '-C ', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('--config', '--config', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('-o', '-o', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--output', '--output', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--token', '--token', [CompletionResultType]::ParameterName, 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)')
            [CompletionResult]::new('--concurrency', '--concurrency', [CompletionResultType]::ParameterName, 'Maximum number of concurrent probes and upstream lookups')
            [CompletionResult]::new('--timeout', '--timeout', [CompletionResultType]::ParameterName, 'Per-target probe and HTTP timeout in seconds')
            [CompletionResult]::new('--cache-ttl', '--cache-ttl', [CompletionResultType]::ParameterName, 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)')
            [CompletionResult]::new('--outdated-only', '--outdated-only', [CompletionResultType]::ParameterName, 'Show only targets that are outdated, floating, or errored')
            [CompletionResult]::new('--fail-on-outdated', '--fail-on-outdated', [CompletionResultType]::ParameterName, 'Exit with code 2 when outdated targets or floating compose tags are found')
            [CompletionResult]::new('--fail-on-error', '--fail-on-error', [CompletionResultType]::ParameterName, 'Exit with code 3 when any target probe or upstream lookup errors')
            [CompletionResult]::new('--include-prereleases', '--include-prereleases', [CompletionResultType]::ParameterName, 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)')
            [CompletionResult]::new('--no-cache', '--no-cache', [CompletionResultType]::ParameterName, 'Bypass and disable the local upstream metadata disk cache')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'relwatch;init' {
            [CompletionResult]::new('-C', '-C ', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('--config', '--config', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('-o', '-o', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--output', '--output', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--token', '--token', [CompletionResultType]::ParameterName, 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)')
            [CompletionResult]::new('--concurrency', '--concurrency', [CompletionResultType]::ParameterName, 'Maximum number of concurrent probes and upstream lookups')
            [CompletionResult]::new('--timeout', '--timeout', [CompletionResultType]::ParameterName, 'Per-target probe and HTTP timeout in seconds')
            [CompletionResult]::new('--cache-ttl', '--cache-ttl', [CompletionResultType]::ParameterName, 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)')
            [CompletionResult]::new('-f', '-f', [CompletionResultType]::ParameterName, 'Overwrite an existing .relwatch.toml file')
            [CompletionResult]::new('--force', '--force', [CompletionResultType]::ParameterName, 'Overwrite an existing .relwatch.toml file')
            [CompletionResult]::new('--outdated-only', '--outdated-only', [CompletionResultType]::ParameterName, 'Show only targets that are outdated, floating, or errored')
            [CompletionResult]::new('--fail-on-outdated', '--fail-on-outdated', [CompletionResultType]::ParameterName, 'Exit with code 2 when outdated targets or floating compose tags are found')
            [CompletionResult]::new('--fail-on-error', '--fail-on-error', [CompletionResultType]::ParameterName, 'Exit with code 3 when any target probe or upstream lookup errors')
            [CompletionResult]::new('--include-prereleases', '--include-prereleases', [CompletionResultType]::ParameterName, 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)')
            [CompletionResult]::new('--no-cache', '--no-cache', [CompletionResultType]::ParameterName, 'Bypass and disable the local upstream metadata disk cache')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'relwatch;doctor' {
            [CompletionResult]::new('-C', '-C ', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('--config', '--config', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('-o', '-o', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--output', '--output', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--token', '--token', [CompletionResultType]::ParameterName, 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)')
            [CompletionResult]::new('--concurrency', '--concurrency', [CompletionResultType]::ParameterName, 'Maximum number of concurrent probes and upstream lookups')
            [CompletionResult]::new('--timeout', '--timeout', [CompletionResultType]::ParameterName, 'Per-target probe and HTTP timeout in seconds')
            [CompletionResult]::new('--cache-ttl', '--cache-ttl', [CompletionResultType]::ParameterName, 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)')
            [CompletionResult]::new('--outdated-only', '--outdated-only', [CompletionResultType]::ParameterName, 'Show only targets that are outdated, floating, or errored')
            [CompletionResult]::new('--fail-on-outdated', '--fail-on-outdated', [CompletionResultType]::ParameterName, 'Exit with code 2 when outdated targets or floating compose tags are found')
            [CompletionResult]::new('--fail-on-error', '--fail-on-error', [CompletionResultType]::ParameterName, 'Exit with code 3 when any target probe or upstream lookup errors')
            [CompletionResult]::new('--include-prereleases', '--include-prereleases', [CompletionResultType]::ParameterName, 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)')
            [CompletionResult]::new('--no-cache', '--no-cache', [CompletionResultType]::ParameterName, 'Bypass and disable the local upstream metadata disk cache')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'relwatch;completions' {
            [CompletionResult]::new('-C', '-C ', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('--config', '--config', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('-o', '-o', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--output', '--output', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--token', '--token', [CompletionResultType]::ParameterName, 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)')
            [CompletionResult]::new('--concurrency', '--concurrency', [CompletionResultType]::ParameterName, 'Maximum number of concurrent probes and upstream lookups')
            [CompletionResult]::new('--timeout', '--timeout', [CompletionResultType]::ParameterName, 'Per-target probe and HTTP timeout in seconds')
            [CompletionResult]::new('--cache-ttl', '--cache-ttl', [CompletionResultType]::ParameterName, 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)')
            [CompletionResult]::new('--outdated-only', '--outdated-only', [CompletionResultType]::ParameterName, 'Show only targets that are outdated, floating, or errored')
            [CompletionResult]::new('--fail-on-outdated', '--fail-on-outdated', [CompletionResultType]::ParameterName, 'Exit with code 2 when outdated targets or floating compose tags are found')
            [CompletionResult]::new('--fail-on-error', '--fail-on-error', [CompletionResultType]::ParameterName, 'Exit with code 3 when any target probe or upstream lookup errors')
            [CompletionResult]::new('--include-prereleases', '--include-prereleases', [CompletionResultType]::ParameterName, 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)')
            [CompletionResult]::new('--no-cache', '--no-cache', [CompletionResultType]::ParameterName, 'Bypass and disable the local upstream metadata disk cache')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'relwatch;man' {
            [CompletionResult]::new('-C', '-C ', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('--config', '--config', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('-o', '-o', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--output', '--output', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--token', '--token', [CompletionResultType]::ParameterName, 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)')
            [CompletionResult]::new('--concurrency', '--concurrency', [CompletionResultType]::ParameterName, 'Maximum number of concurrent probes and upstream lookups')
            [CompletionResult]::new('--timeout', '--timeout', [CompletionResultType]::ParameterName, 'Per-target probe and HTTP timeout in seconds')
            [CompletionResult]::new('--cache-ttl', '--cache-ttl', [CompletionResultType]::ParameterName, 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)')
            [CompletionResult]::new('--outdated-only', '--outdated-only', [CompletionResultType]::ParameterName, 'Show only targets that are outdated, floating, or errored')
            [CompletionResult]::new('--fail-on-outdated', '--fail-on-outdated', [CompletionResultType]::ParameterName, 'Exit with code 2 when outdated targets or floating compose tags are found')
            [CompletionResult]::new('--fail-on-error', '--fail-on-error', [CompletionResultType]::ParameterName, 'Exit with code 3 when any target probe or upstream lookup errors')
            [CompletionResult]::new('--include-prereleases', '--include-prereleases', [CompletionResultType]::ParameterName, 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)')
            [CompletionResult]::new('--no-cache', '--no-cache', [CompletionResultType]::ParameterName, 'Bypass and disable the local upstream metadata disk cache')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'relwatch;update' {
            [CompletionResult]::new('--version', '--version', [CompletionResultType]::ParameterName, 'Install a specific release version (e.g. 0.2.0)')
            [CompletionResult]::new('-C', '-C ', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('--config', '--config', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('-o', '-o', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--output', '--output', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--token', '--token', [CompletionResultType]::ParameterName, 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)')
            [CompletionResult]::new('--concurrency', '--concurrency', [CompletionResultType]::ParameterName, 'Maximum number of concurrent probes and upstream lookups')
            [CompletionResult]::new('--timeout', '--timeout', [CompletionResultType]::ParameterName, 'Per-target probe and HTTP timeout in seconds')
            [CompletionResult]::new('--cache-ttl', '--cache-ttl', [CompletionResultType]::ParameterName, 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)')
            [CompletionResult]::new('--check', '--check', [CompletionResultType]::ParameterName, 'Check if an update is available without installing it')
            [CompletionResult]::new('-y', '-y', [CompletionResultType]::ParameterName, 'Skip confirmation prompt')
            [CompletionResult]::new('--yes', '--yes', [CompletionResultType]::ParameterName, 'Skip confirmation prompt')
            [CompletionResult]::new('--outdated-only', '--outdated-only', [CompletionResultType]::ParameterName, 'Show only targets that are outdated, floating, or errored')
            [CompletionResult]::new('--fail-on-outdated', '--fail-on-outdated', [CompletionResultType]::ParameterName, 'Exit with code 2 when outdated targets or floating compose tags are found')
            [CompletionResult]::new('--fail-on-error', '--fail-on-error', [CompletionResultType]::ParameterName, 'Exit with code 3 when any target probe or upstream lookup errors')
            [CompletionResult]::new('--include-prereleases', '--include-prereleases', [CompletionResultType]::ParameterName, 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)')
            [CompletionResult]::new('--no-cache', '--no-cache', [CompletionResultType]::ParameterName, 'Bypass and disable the local upstream metadata disk cache')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'relwatch;self-update' {
            [CompletionResult]::new('--version', '--version', [CompletionResultType]::ParameterName, 'Install a specific release version (e.g. 0.2.0)')
            [CompletionResult]::new('-C', '-C ', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('--config', '--config', [CompletionResultType]::ParameterName, 'Path to explicit configuration file (overrides project-local and user global configs)')
            [CompletionResult]::new('-o', '-o', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--output', '--output', [CompletionResultType]::ParameterName, 'Output format')
            [CompletionResult]::new('--token', '--token', [CompletionResultType]::ParameterName, 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)')
            [CompletionResult]::new('--concurrency', '--concurrency', [CompletionResultType]::ParameterName, 'Maximum number of concurrent probes and upstream lookups')
            [CompletionResult]::new('--timeout', '--timeout', [CompletionResultType]::ParameterName, 'Per-target probe and HTTP timeout in seconds')
            [CompletionResult]::new('--cache-ttl', '--cache-ttl', [CompletionResultType]::ParameterName, 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)')
            [CompletionResult]::new('--check', '--check', [CompletionResultType]::ParameterName, 'Check if an update is available without installing it')
            [CompletionResult]::new('-y', '-y', [CompletionResultType]::ParameterName, 'Skip confirmation prompt')
            [CompletionResult]::new('--yes', '--yes', [CompletionResultType]::ParameterName, 'Skip confirmation prompt')
            [CompletionResult]::new('--outdated-only', '--outdated-only', [CompletionResultType]::ParameterName, 'Show only targets that are outdated, floating, or errored')
            [CompletionResult]::new('--fail-on-outdated', '--fail-on-outdated', [CompletionResultType]::ParameterName, 'Exit with code 2 when outdated targets or floating compose tags are found')
            [CompletionResult]::new('--fail-on-error', '--fail-on-error', [CompletionResultType]::ParameterName, 'Exit with code 3 when any target probe or upstream lookup errors')
            [CompletionResult]::new('--include-prereleases', '--include-prereleases', [CompletionResultType]::ParameterName, 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)')
            [CompletionResult]::new('--no-cache', '--no-cache', [CompletionResultType]::ParameterName, 'Bypass and disable the local upstream metadata disk cache')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
        'relwatch;help' {
            [CompletionResult]::new('check', 'check', [CompletionResultType]::ParameterValue, 'Check installed vs upstream versions for configured targets')
            [CompletionResult]::new('upgrade', 'upgrade', [CompletionResultType]::ParameterValue, 'Check targets and run configured upgrade_cmd for outdated targets')
            [CompletionResult]::new('notify', 'notify', [CompletionResultType]::ParameterValue, 'Fetch GitHub release notifications and compare against installed targets')
            [CompletionResult]::new('compose', 'compose', [CompletionResultType]::ParameterValue, 'Scan Docker Compose files for floating tags and check upstream OCI tags')
            [CompletionResult]::new('list', 'list', [CompletionResultType]::ParameterValue, 'List configured targets without executing probes or network calls')
            [CompletionResult]::new('init', 'init', [CompletionResultType]::ParameterValue, 'Write a starter .relwatch.toml in the current directory')
            [CompletionResult]::new('doctor', 'doctor', [CompletionResultType]::ParameterValue, 'Check token resolution, config schema, and external probe dependencies')
            [CompletionResult]::new('completions', 'completions', [CompletionResultType]::ParameterValue, 'Generate shell completions to stdout')
            [CompletionResult]::new('man', 'man', [CompletionResultType]::ParameterValue, 'Generate UNIX roff man page to stdout')
            [CompletionResult]::new('update', 'update', [CompletionResultType]::ParameterValue, 'Self-update relwatch from GitHub Releases')
            [CompletionResult]::new('help', 'help', [CompletionResultType]::ParameterValue, 'Print this message or the help of the given subcommand(s)')
            break
        }
        'relwatch;help;check' {
            break
        }
        'relwatch;help;upgrade' {
            break
        }
        'relwatch;help;notify' {
            break
        }
        'relwatch;help;compose' {
            break
        }
        'relwatch;help;list' {
            break
        }
        'relwatch;help;init' {
            break
        }
        'relwatch;help;doctor' {
            break
        }
        'relwatch;help;completions' {
            break
        }
        'relwatch;help;man' {
            break
        }
        'relwatch;help;update' {
            break
        }
        'relwatch;help;help' {
            break
        }
    })

    $completions.Where{ $_.CompletionText -like "$wordToComplete*" } |
        Sort-Object -Property ListItemText
}
