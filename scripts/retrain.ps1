# Records, trains and evaluates in one run.
#
# Three recordings are needed for an honest result: two batches to train on and a third to
# be scored against, plus screens from programs that are not the training application. This
# script does all of it and prints one summary, so the numbers are produced by the same code
# every time rather than by whatever was done by hand.
#
#   powershell -File scripts/retrain.ps1
#
# It takes a while: every scenario waits for a real program to draw and settle.

param(
    [string]$Model = "models/page.json",
    # How many independent recording batches to train on. Each batch is a full set of
    # scenarios, so this is the knob on corpus size.
    [int]$TrainBatches = 2,
    # Train on the legacy Grok corpus alone; only for measuring what one application teaches. The
    # second training application is Codex, recorded by scripts/capture-codex.ps1 into corpus/codex.
    [switch]$SkipCodex,
    # The kept Grok recordings that stand in for fresh batches. The installed Grok's turns fail on
    # this machine (the local proxy answers `serialization error: missing field sequence_number`),
    # so the material that still draws Thought and ToolCall is what was recorded while it worked.
    [string]$GrokCorpus = "corpus\grok-legacy"
)

# A child program can print a warning on stderr — a console control event, a missing hook —
# and PowerShell 5.1 treats that as a terminating error. The script's own failures are read
# from exit codes instead, so a warning must not stop it.
$ErrorActionPreference = "Continue"
$repo = Split-Path -Parent $PSScriptRoot
$capture = Join-Path $repo "target\debug\ui-lm-capture.exe"
$sessionRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("ui-lm-retrain-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $sessionRoot | Out-Null

# Shapes the training application never draws: an edit report, which is what a diff
# component is made of. Without screens like these the component is invisible to the model.
$diffProgram = Join-Path $sessionRoot "diff.py"
@'
import sys, time
out = sys.stdout.buffer
def line(t):
    out.write(t.encode("utf-8") + b"\r\n"); out.flush()
line("Changes to config.txt")
line("")
line("  - retries = 3")
line("  + retries = 5")
line("")
line("  - timeout = 30")
line("  + timeout = 60")
line("")
line("2 lines changed")
time.sleep(3)
'@ | Set-Content -LiteralPath $diffProgram -Encoding UTF8

function Record-Diffs([string]$name) {
    $out = Join-Path $sessionRoot $name
    & $capture record --rows 20 --cols 70 --out $out --stop-after 4500 -- python $diffProgram *> $null
    return $out
}

# Two training batches.
$trainSessions = @()
foreach ($batch in 1..$TrainBatches) {
    $log = Join-Path $sessionRoot "corpus-$batch.txt"
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $repo "scripts\build-corpus.ps1") -SkipGrok -Keep -Out (Join-Path $sessionRoot "corpus$batch") *> $log
    # `-Out` is where the pairs are written; the recordings are kept in the script's own
    # scratch directory and it says where. Reading that rather than guessing is the
    # difference between training on the corpus and training on one screen.
    $kept = (Get-Content -LiteralPath $log | Select-String -Pattern 'recordings kept at (.+)$').Matches.Groups[1].Value.Trim()
    Get-ChildItem -LiteralPath $kept -Directory | ForEach-Object { $trainSessions += $_.FullName }
    Write-Host "training batch $batch recorded"
}
foreach ($name in @("diff-a", "diff-b")) {
    $trainSessions += Record-Diffs $name
}

# A diff is made of minus and plus lines, and the model has to see enough of them to be
# able to produce the component at all. Two screens gave four rows out of eight thousand and
# the model never learned it, so this records a dozen varied edit reports instead.
$edits = @(
    @("config.txt", "retries = 3", "retries = 5"),
    @("server.toml", "port = 8080", "port = 9090"),
    @("styles.css", "color: red", "color: navy"),
    @("notes.md", "draft", "final"),
    @("plan.py", "steps = 4", "steps = 6"),
    @("readme.md", "install", "set up"),
    @("data.csv", "12,7", "14,7"),
    @("route.js", "path: /old", "path: /new"),
    @("schema.sql", "INT", "BIGINT"),
    @("make.sh", "make test", "make check"),
    @("theme.json", '"dark"', '"darker"'),
    @("limit.conf", "max = 100", "max = 250")
)
$variant = 0
foreach ($edit in $edits) {
    $variant += 1
    $script = Join-Path $sessionRoot ("diff-$variant.py")
    $body = @"
import sys, time
out = sys.stdout.buffer
def line(t):
    out.write(t.encode('utf-8') + b'\r\n'); out.flush()
line('Changes to $($edit[0])')
line('')
line('  - $($edit[1])')
line('  + $($edit[2])')
line('')
line('1 line changed')
time.sleep(2)
"@
    Set-Content -LiteralPath $script -Value $body -Encoding UTF8
    $out = Join-Path $sessionRoot "edit-$variant"
    & $capture record --rows 16 --cols 70 --out $out --stop-after 3500 -- python $script *> $null
    if (Test-Path (Join-Path $out "session.json")) { $trainSessions += $out }
}
Write-Host "recorded $($edits.Count) edit screens"

# The training application's material is a kept corpus, because its turns cannot be recorded on this machine any
# more. It is local like the rest of the corpus; a missing one is said plainly rather than trained around, and a
# corpus that holds no Thought or ToolCall row fails here rather than producing a model blind to those kinds.
$grokRoot = if ([System.IO.Path]::IsPathRooted($GrokCorpus)) { $GrokCorpus } else { Join-Path $repo $GrokCorpus }
$grokSessions = @()
if (Test-Path $grokRoot) {
    $grokSessions = @(Get-ChildItem -LiteralPath $grokRoot -Directory |
        Where-Object { Test-Path (Join-Path $_.FullName "session.json") })
}
if ($grokSessions.Count -eq 0) {
    Write-Host ("no Grok recordings at {0}: point -GrokCorpus at kept sessions recorded while the application worked" -f $grokRoot)
    exit 1
}
$structured = 0
foreach ($session in $grokSessions) {
    $pages = @(& $capture page --session $session.FullName --all 2>$null)
    if ($pages | Select-String -Pattern '"component":"(Thought|ToolCall)"' -Quiet) { $structured++ }
    $trainSessions += $session.FullName
}
if ($structured -eq 0) {
    Write-Host "the Grok recordings hold no Thought or ToolCall rows, so they cannot teach the model those kinds"
    exit 1
}
Write-Host ("training on {0} kept Grok session(s), {1} holding structure" -f $grokSessions.Count, $structured)

# The second training application: Codex CLI sessions. They are training data on purpose - the held-out application
# remains Freebuff, which none of this touches. The folder is local like the rest of the corpus, so a missing one is
# said plainly rather than trained around.
$codexRoot = Join-Path $repo "corpus\codex"
$codexSessions = @()
if (Test-Path $codexRoot) {
    $codexSessions = @(Get-ChildItem -LiteralPath $codexRoot -Directory |
        Where-Object { Test-Path (Join-Path $_.FullName "session.json") })
}
if (-not $SkipCodex -and $codexSessions.Count -eq 0) {
    Write-Host "no Codex recordings: run scripts\capture-codex.ps1, or pass -SkipCodex to train on the legacy Grok corpus alone"
    exit 1
}
foreach ($session in $codexSessions) { $trainSessions += $session.FullName }
Write-Host ("training on {0} Codex session(s)" -f $codexSessions.Count)

# Training pairs.
$pairs = Join-Path $sessionRoot "train.jsonl"
$arguments = @("dataset", "--out", $pairs, "--scrub")
foreach ($session in $trainSessions) { $arguments += @("--session", $session) }
& $capture @arguments *> $null
Write-Host "exported $((Get-Content $pairs).Count) pair(s)"

# Train.
# The pairs are the model's real input, and training is deterministic given them: two runs on one pairs file gave the same
# digest while five retrains on five fresh recordings gave five (rounds 143-146). They are kept beside the model so a digest
# can be re-derived months later without re-recording the world, and their own digest is printed for comparing.
$kept = Join-Path $repo "models\page.pairs.jsonl"
Copy-Item -LiteralPath $pairs -Destination $kept -Force
Write-Host ("pairs kept: {0} ({1:N0} bytes, sha256 {2})" -f $kept, (Get-Item $kept).Length,
    (Get-FileHash -LiteralPath $kept -Algorithm SHA256).Hash.Substring(0, 16))
& python (Join-Path $repo "scripts\train_model.py") $pairs (Join-Path $repo $Model) | Write-Host

# Two evaluations: a fresh batch of non-agent programs, and one from other applications. The training
# application's own unseen material lives in the evaluation sets (check-all), not here: it cannot be recorded
# again while its turns fail.
$evalLog = Join-Path $sessionRoot "eval.txt"
& powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $repo "scripts\build-corpus.ps1") -SkipGrok -Keep -Out (Join-Path $sessionRoot "eval") *> $evalLog
$grokEval = @("score", "--model", $Model)
$evalKept = (Get-Content -LiteralPath $evalLog | Select-String -Pattern 'recordings kept at (.+)$').Matches.Groups[1].Value.Trim()
Get-ChildItem -LiteralPath $evalKept -Directory | ForEach-Object { $grokEval += @("--session", $_.FullName) }
Write-Host ""
Write-Host "=== unseen batch, non-agent programs ==="
& $capture @grokEval

& powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $repo "scripts\build-nongrok.ps1") -Out (Join-Path $sessionRoot "nongrok") | Out-Null
$otherEval = @("score", "--model", $Model)
Get-ChildItem -LiteralPath (Join-Path $sessionRoot "nongrok") -Directory | ForEach-Object { $otherEval += @("--session", $_.FullName) }
Write-Host "=== unseen batch, other applications ==="
& $capture @otherEval

Write-Host ""
Write-Host "recordings kept at $sessionRoot"
