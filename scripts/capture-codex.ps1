# Records Codex CLI sessions for training and for a held-out evaluation.
#
#   powershell -File scripts/capture-codex.ps1                  # the training set, into corpus/codex
#   powershell -File scripts/capture-codex.ps1 -Set fresh -Out eval/codex
#   powershell -File scripts/capture-codex.ps1 -Only codex-read
#
# Codex 0.167 draws a task TUI whose tool rows are `• Ran <command>`, whose output sits under a `└` and whose answer
# starts with a `•`. A bare `codex` opens the Agent Command Center instead of a task, so every scenario passes its
# prompt as an argument - measured by hand before this script existed.
#
# The scratch repository lives at one fixed path under the temp directory: Codex trusts a folder the first time it is
# opened by the user, and a fresh path per scenario would put a trust dialog in front of every recording. Its contents
# are reset before each scenario, never the path. The 8 s Enter is a no-op once the folder is trusted and accepts the
# dialog if it ever appears again.
#
# PowerShell variable names are case-insensitive: a `$repo` for the project root and a `$Repo` parameter for the
# scratch folder are **one variable**, and the first version of this script reset and recorded inside the project
# itself. The names here are `$projectRoot` and `$Scratch`, and a guard refuses a scratch path equal to the project
# before anything is removed.
#
# Recordings are research material and stay local, like the hard cases: `corpus/` and `eval/` are ignored.

param(
    [string]$Out = "",
    [ValidateSet("train", "fresh")]
    [string]$Set = "train",
    [string]$Only = "",
    [string]$Scratch = (Join-Path $env:TEMP "ui-lm-codex-repo")
)

$ErrorActionPreference = "Continue"
$projectRoot = Split-Path -Parent $PSScriptRoot
if ([System.IO.Path]::GetFullPath($Scratch).TrimEnd('\') -eq
    [System.IO.Path]::GetFullPath($projectRoot).TrimEnd('\')) {
    throw "the scratch repository cannot be the project itself ($Scratch)"
}
$capture = Join-Path $projectRoot "target\debug\ui-lm-capture.exe"
if (-not (Test-Path $capture)) { throw "build first: cargo build --workspace" }
if (-not (Get-Command codex -ErrorAction SilentlyContinue)) {
    Write-Host "codex is not on PATH, so nothing was recorded"
    exit 1
}
if (-not $Out) { $Out = if ($Set -eq "train") { "corpus\codex" } else { "eval\codex" } }
if (-not [System.IO.Path]::IsPathRooted($Out)) { $Out = Join-Path $projectRoot $Out }

# A colour-capable terminal, and no inherited NO_COLOR: a screen recorded without colour is a screen with less in it.
Remove-Item Env:NO_COLOR -ErrorAction SilentlyContinue
$env:TERM = "xterm-256color"
$env:COLORTERM = "truecolor"

# Each scenario names itself, its prompt and how long the turn is given to finish. The stop-after is a ceiling, not a
# wait: a session ends when the screen settles and the span runs out, and the turn's own answer is in the frames.
$train = @(
    @{ name = "codex-read";    prompt = "Read notes.txt and tell me what its first line says.";                                  stop = 150000 },
    @{ name = "codex-create";  prompt = "Create greeting.txt containing exactly one line: hello from codex. Then tell me the file exists."; stop = 180000 },
    @{ name = "codex-edit";    prompt = "In notes.txt, change beta to BETA. Show me the change you made.";                       stop = 180000 },
    @{ name = "codex-search";  prompt = "Search this repository for the word alpha and tell me which files contain it.";          stop = 180000 },
    @{ name = "codex-diff";    prompt = "Run git diff, then explain in one sentence what changed.";                              stop = 150000 },
    @{ name = "codex-command"; prompt = "Run git status and list every file it reports.";                                        stop = 150000 },
    @{ name = "codex-fix";     prompt = "bug.py adds two numbers as text and prints the wrong total. Fix the bug, then run the script to show the right total."; stop = 240000 },
    @{ name = "codex-explain"; prompt = "In two sentences, explain what this repository contains.";                               stop = 150000 },
    @{ name = "codex-plan";    prompt = "Write a short plan to add a README.md to this repository, then carry it out.";           stop = 240000 },
    @{ name = "codex-missing"; prompt = "Delete the file missing.txt and report what happened.";                                  stop = 150000 }
)

$fresh = @(
    @{ name = "codex-fresh-read";   prompt = "Read data.csv and tell me how many data rows it has.";                              stop = 150000 },
    @{ name = "codex-fresh-count";  prompt = "Count the .py files in this repository and name them.";                             stop = 150000 },
    @{ name = "codex-fresh-write";  prompt = "Create todo.txt with three one-word items: plan, build, ship.";                     stop = 180000 },
    @{ name = "codex-fresh-diff";   prompt = "Make a small edit to data.csv, then show me the git diff of your change.";          stop = 180000 },
    @{ name = "codex-fresh-reason"; prompt = "What would break if notes.txt were deleted? Answer in one sentence.";               stop = 150000 },
    @{ name = "codex-fresh-fix";    prompt = "bug.py prints total: 23 instead of 5. Fix it so it prints 5, then run it.";         stop = 240000 }
)

$scenarios = if ($Set -eq "train") { $train } else { $fresh }
if ($Only) { $scenarios = @($scenarios | Where-Object { $_.name -eq $Only }) }
if ($scenarios.Count -eq 0) { Write-Host "no scenario named $Only"; exit 1 }

if (Test-Path $Scratch) { Remove-Item -LiteralPath $Scratch -Recurse -Force }
New-Item -ItemType Directory -Force -Path $Scratch | Out-Null
New-Item -ItemType Directory -Force -Path $Out | Out-Null

$recorded = @()
foreach ($scenario in $scenarios) {
    Remove-Item -LiteralPath $Scratch -Recurse -Force -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force -Path $Scratch | Out-Null
    Set-Content -LiteralPath (Join-Path $Scratch "notes.txt") -Value @("alpha", "beta") -Encoding ASCII
    Set-Content -LiteralPath (Join-Path $Scratch "bug.py") -Value @('a = "2"', 'b = "3"', 'print("total:", a + b)') -Encoding ASCII
    Set-Content -LiteralPath (Join-Path $Scratch "data.csv") -Value @("name,count", "apples,12", "pears,7") -Encoding ASCII
    & git -C $Scratch init -q 2>$null
    & git -C $Scratch config user.email "capture@example.com" 2>$null
    & git -C $Scratch config user.name "capture" 2>$null
    & git -C $Scratch add -A 2>$null
    & git -C $Scratch commit -qm "seed" 2>$null
    # An uncommitted change, so the diff scenario has a diff to show.
    Add-Content -LiteralPath (Join-Path $Scratch "notes.txt") -Value "gamma" -Encoding ASCII

    $keys = Join-Path $env:TEMP ("ui-lm-codex-" + [guid]::NewGuid().ToString("N") + ".keys")
    # An Enter at 8 s: accepts a folder-trust dialog if one appears, otherwise harmless.
    Set-Content -LiteralPath $keys -Value @("8000 \r") -Encoding ASCII
    $session = Join-Path $Out $scenario.name
    Write-Host ("recording {0}..." -f $scenario.name)
    & $capture record --rows 40 --cols 120 --out $session --cwd $Scratch --stop-after $scenario.stop `
        --script $keys -- codex -c approval_policy=never $scenario.prompt *> $null
    Remove-Item -LiteralPath $keys -Force -ErrorAction SilentlyContinue
    if (Test-Path (Join-Path $session "session.json")) {
        $recorded += $session
        $summary = (& $capture summarize --session $session 2>&1 | Select-Object -First 1) -join ""
        Write-Host ("  {0}" -f $summary.Trim())
    } else {
        Write-Host ("  {0} wrote no session" -f $scenario.name)
    }
}

Write-Host ("recorded {0} of {1} scenario(s) into {2}" -f $recorded.Count, $scenarios.Count, (Resolve-Path $Out))
if ($recorded.Count -eq 0) { exit 1 }
