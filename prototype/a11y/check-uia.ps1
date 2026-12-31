# Step 5 on Windows (prototype.md D): the screen reader tree of P7 or P4 as UI Automation shows it.
# Expects a running `shell --piece p7 ...` (passes when all 200 bubbles are there) or `shell --piece p4 --pose hold`
# (passes when the field `Test` is there with the value the run typed).
param([string]$Piece = "p7")
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [System.Windows.Automation.AutomationElement]
$name = New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, "Holm prototype $($Piece.ToUpper())")
$win = $null
for ($i = 0; $i -lt 20 -and -not $win; $i++) { $win = $A::RootElement.FindFirst("Children", $name); if (-not $win) { Start-Sleep -Milliseconds 500 } }
if (-not $win) { Write-Output "screen reader (UIA): FAILED, no window"; exit 1 }
$all = $win.FindAll("Descendants", [System.Windows.Automation.Condition]::TrueCondition)
$types = $all | ForEach-Object { $_.Current.ControlType.ProgrammaticName }
$field = $all | Where-Object { $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Edit -and $_.Current.Name -eq "Test" }
$items = @($all | Where-Object { $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::ListItem }).Count
$value = if ($field) { $field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value } else { "" }
Write-Output "screen reader (UIA): $($all.Count) nodes; field Test: $([bool]$field) value '$value'; list items: $items"
($types | Group-Object | ForEach-Object { "  $($_.Name): $($_.Count)" })
$ok = if ($Piece -eq "p4") { $field -and $value -eq "Grüße, 日本語, مرحبا بالعالم" } else { $items -eq 200 }
if ($ok) { Write-Output "screen reader (UIA): passed" } else { Write-Output "screen reader (UIA): FAILED"; exit 1 }
