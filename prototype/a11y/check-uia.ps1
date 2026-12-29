# Step 5 on Windows (prototype.md D): the P7 window's screen reader tree as UI Automation shows it.
# Expects a running `shell --piece p7 ...`; passes when the field `Test` and all 200 bubbles are there.
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [System.Windows.Automation.AutomationElement]
$name = New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, "Holm prototype P7")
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
if ($field -and $items -eq 200) { Write-Output "screen reader (UIA): passed" } else { Write-Output "screen reader (UIA): FAILED"; exit 1 }
