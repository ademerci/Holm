using System;
using System.Collections.Generic;
using System.Linq;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Threading;
using Holm.App.Controls;
using WinNotch;

namespace Holm.App;

/// <summary>
/// Reminders typed in plain words ("20 min laundry", "14:30 dentist") in the open notch; the notch speaks up on
/// time with "+10 min" and "OK". They are kept in the settings, so they survive a restart; one missed while the PC
/// was off shows as soon as Holm starts.
/// </summary>
public sealed partial class NotchWindow
{
    const string BellGlyph = "";
    ReminderList _reminders = null!;
    readonly DispatcherTimer _reminderTick = new();
    long _lastReminderRemove; // a double-click on × must not also delete the row that slides into place

    readonly StackPanel _remindersPage = new() { IsVisible = false };
    readonly TextBox _reminderBox = NotchTextBox();
    readonly TextBlock _reminderPlaceholder = Placeholder("20 min laundry · 14:30 dentist · tomorrow 9:00 call");
    readonly TextBlock _reminderHint = new() { FontSize = 11, Foreground = Dim, Margin = new Thickness(4, 6, 0, 10), TextTrimming = TextTrimming.CharacterEllipsis };
    readonly StackPanel _reminderRows = new();

    // Idle: the next reminder today, on the right of the closed notch
    readonly StackPanel _idleReminder = new() { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Center, IsVisible = false };
    readonly TextBlock _idleReminderTime = new() { FontSize = 11, FontWeight = FontWeight.SemiBold, Foreground = TimerOrange, Margin = new Thickness(4, 0, 0, 0), VerticalAlignment = VerticalAlignment.Center };

    Control BuildRemindersPage()
    {
        _reminders = new ReminderList(_settings.ReminderList);
        _reminderTick.Tick += (_, _) => CheckReminders();

        _idleReminder.Children.Add(new TextBlock { Text = BellGlyph, FontFamily = IconFont, FontSize = 10, Foreground = TimerOrange, VerticalAlignment = VerticalAlignment.Center });
        _idleReminder.Children.Add(_idleReminderTime);
        _idleView.Children.Add(_idleReminder);

        _reminderBox.MaxLength = 200;
        _reminderBox.TextChanged += (_, _) => OnReminderTyped();
        _reminderBox.AddHandler(KeyDownEvent, (_, e) =>
        {
            if (e.Key != Key.Enter) return;
            e.Handled = true;
            var now = DateTime.UtcNow;
            if (!ReminderParser.TryParse(_reminderBox.Text, now, TimeZoneInfo.Local, out var due, out var text))
            {
                if ((_reminderBox.Text ?? "").Trim().Length > 0) _reminderHint.Text = L10n.T("Couldn’t find a time – try “20 min laundry” or “14:30 dentist”");
                return;
            }
            _reminderBox.Text = "";
            AddReminder(text, due);
        }, RoutingStrategies.Tunnel);
        AllowTyping(_reminderBox);
        var field = new Grid();
        field.Children.Add(_reminderBox);
        field.Children.Add(_reminderPlaceholder);
        _remindersPage.Children.Add(PageTitle(L10n.T("Reminders")));
        _remindersPage.Children.Add(field);
        _remindersPage.Children.Add(_reminderHint);
        _remindersPage.Children.Add(new ScrollViewer
        {
            Content = _reminderRows,
            MaxHeight = 168,
            VerticalScrollBarVisibility = Avalonia.Controls.Primitives.ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = Avalonia.Controls.Primitives.ScrollBarVisibility.Disabled,
        });
        return _remindersPage;
    }

    /// <summary>Shows what has come due and plans the next look for the moment the next one is due.</summary>
    void CheckReminders()
    {
        _reminderTick.Stop();
        if (!_settings.Reminders) return;
        var due = _reminders.TakeDue(DateTime.UtcNow);
        if (due.Count > 0)
        {
            _settings.Save();
            RemindNow(due);
            ShowReminderRows();
        }
        if (_reminders.Wait(DateTime.UtcNow) is { } wait)
        {
            _reminderTick.Interval = wait + TimeSpan.FromMilliseconds(50);
            _reminderTick.Start();
        }
    }

    void RemindNow(List<Reminder> due)
    {
        var first = due[0];
        Diag.Log($"Reminder due ({due.Count})");
        _sound.PlayAlarm();
        Achieve(AchievementBook.Reminders, due.Count);
        string when = first.Due.ToLocalTime().ToString("HH:mm");
        string subtitle = due.Count == 1 ? L10n.Format("Reminder · {0}", when) : L10n.Format("Reminder · {0} · and {1} more", when, due.Count - 1);
        if (_busy || _installingUpdate)
        {
            // A transfer or an update is showing: don't take its place.
            ShowPeek(BellGlyph, first.Text, when, null, seconds: 10, glyphBrush: TimerOrange);
            return;
        }
        ShowTask(BellGlyph, TimerOrange, first.Text, subtitle, null,
                 ("+10 min", () => { HideTask(); AddReminder(first.Text, DateTime.UtcNow.AddMinutes(10)); }), ("OK", HideTask));
        _taskHide.Interval = TimeSpan.FromSeconds(60);
        _taskHide.Start();
    }

    void AddReminder(string text, DateTime dueUtc)
    {
        _reminders.Add(text, dueUtc);
        _settings.Save();
        ShowReminderRows();
        CheckReminders();
    }

    // ───────────── the page ─────────────

    void OnReminderTyped()
    {
        string typed = _reminderBox.Text ?? "";
        _reminderPlaceholder.IsVisible = typed.Length == 0;
        var now = DateTime.UtcNow;
        if (typed.Trim().Length == 0)
            _reminderHint.Text = L10n.T("Type a time and what for – Enter to add");
        else if (ReminderParser.TryParse(typed, now, TimeZoneInfo.Local, out var due, out var text))
            _reminderHint.Text = L10n.Format("{0} · {1} · Enter to add", text, ReminderParser.Describe(due, now, TimeZoneInfo.Local));
        else
            _reminderHint.Text = L10n.T("Add a time: 20 min, 1 h, 14:30, 9 Uhr, tomorrow 8:15");
    }

    void ShowReminderRows()
    {
        _reminderRows.Children.Clear();
        var now = DateTime.UtcNow;
        foreach (var reminder in _reminders.Items)
        {
            var row = new Grid { Margin = new Thickness(2, 0, 0, 6), ColumnDefinitions = new ColumnDefinitions("Auto,*,Auto,Auto") };
            row.Children.Add(new TextBlock { Text = BellGlyph, FontFamily = IconFont, FontSize = 12, Foreground = TimerOrange, VerticalAlignment = VerticalAlignment.Center });
            var text = new TextBlock { Text = reminder.Text, FontSize = 13, TextTrimming = TextTrimming.CharacterEllipsis, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(10, 0, 10, 0) };
            Grid.SetColumn(text, 1);
            row.Children.Add(text);
            var when = new TextBlock { Text = ReminderParser.Describe(reminder.Due, now, TimeZoneInfo.Local), FontSize = 12, Foreground = Dim, VerticalAlignment = VerticalAlignment.Center };
            Grid.SetColumn(when, 2);
            row.Children.Add(when);
            var remove = new NotchButton(new TextBlock { Text = "", FontFamily = IconFont, FontSize = 9, Foreground = Dim })
            {
                Width = 24, Height = 24, Margin = new Thickness(6, 0, 0, 0),
            };
            string id = reminder.Id;
            remove.Click += () =>
            {
                if (Environment.TickCount64 - _lastReminderRemove < 400) return;
                HoldOpenAfterUiRebuild();
                _lastReminderRemove = Environment.TickCount64;
                _reminders.Remove(id);
                _settings.Save();
                ShowReminderRows();
                CheckReminders();
            };
            Grid.SetColumn(remove, 3);
            row.Children.Add(remove);
            _reminderRows.Children.Add(row);
        }
        ShowIdleStatus();
        if (_state == NotchState.Expanded && _tool == Tool.Reminders) ApplyState(animate: true);
    }

    void ShowRemindersPage()
    {
        OnReminderTyped();
        ShowReminderRows();
    }

    /// <summary>The right side of the idle notch: the next reminder, when it is within twelve hours.</summary>
    void ShowIdleStatus()
    {
        var next = _settings.Reminders ? _reminders.Items.FirstOrDefault() : null;
        var status = Today.Pick(next?.Due, DateTime.UtcNow, ShelfItems.Count);
        _idleReminder.IsVisible = status == IdleStatus.Reminder;
        _idleShelf.IsVisible = status == IdleStatus.Shelf;
        if (next != null) _idleReminderTime.Text = next.Due.ToLocalTime().ToString("HH:mm");
    }
}
