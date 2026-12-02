using System;
using System.Collections.Generic;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.Primitives;
using Avalonia.Layout;
using Avalonia.Media;
using Holm.App.Controls;
using WinNotch;

namespace Holm.App;

/// <summary>
/// The calculator's two extras, both off until switched on under Settings › Start page. The keypad: the calculator
/// as a phone has it, a big number over round keys (CalculatorKeypad works it out). The scientific keys: a block
/// beside the keypad, or a row under the typed sum that types the function in for you.
/// </summary>
public sealed partial class NotchWindow
{
    const double CalcKeySize = 36;

    static readonly string[] PadKeys = { "C", "±", "%", "/", "7", "8", "9", "*", "4", "5", "6", "-", "1", "2", "3", "+", "0", ".", "=" };
    static readonly string[] ScientificKeys = { "(", ")", "π", "x²", "x³", "^", "√", "1/x", "n!", "sin", "cos", "tan", "ln", "log", "e" };

    readonly CalculatorKeypad _keypad = new();
    readonly StackPanel _calcTyped = new();     // the typed sum and its result: the calculator as it always was
    readonly StackPanel _keypadPanel = new() { HorizontalAlignment = HorizontalAlignment.Center, IsVisible = false };
    readonly TextBlock _keypadNumber = new() { FontSize = 34 };
    readonly Grid _keypadScientific = new() { Margin = new Thickness(0, 0, 10, 0), VerticalAlignment = VerticalAlignment.Bottom };
    readonly UniformGrid _calcScientificRow = new() { Columns = 8, Margin = new Thickness(-2, 6, -2, 0), IsVisible = false };
    readonly List<(string Key, NotchButton Button, IBrush Fill, IBrush Ink, IBrush? Edge, Thickness EdgeWidth)> _keypadKeys = new();

    static string KeyLabel(string key) => key switch { "C" => "AC", "/" => "÷", "*" => "×", "-" => "−", "^" => "xʸ", _ => key };

    /// <summary>What a scientific key types into the sum.</summary>
    static string TypedText(string key) => key switch
    {
        "√" => "sqrt(", "x²" => "^2", "x³" => "^3", "1/x" => "1/(", "n!" => "!", "π" => "pi",
        "sin" or "cos" or "tan" or "ln" or "log" => key + "(",
        _ => key, // ( ) ^ e
    };

    /// <summary>The scientific row under the typed sum, and the keypad with its own block of scientific keys.</summary>
    Control BuildCalculatorKeys()
    {
        foreach (string key in ScientificKeys)
        {
            var button = CalcKey(key, Look.InkA(0x1A), double.NaN, 26, 12, InsertCalc);
            button.Margin = new Thickness(2, 2);
            button.CornerRadius = new CornerRadius(Look.Pick(3, 13));
            _calcScientificRow.Children.Add(button);
        }

        var pad = new Grid { ColumnDefinitions = new ColumnDefinitions("Auto,Auto,Auto,Auto"), RowDefinitions = new RowDefinitions("Auto,Auto,Auto,Auto,Auto") };
        int cell = 0;
        foreach (string key in PadKeys)
        {
            IBrush? fill = key is "+" or "-" or "*" or "/" or "=" ? Look.Accent : key is "C" or "±" or "%" ? Look.InkA(0x4D) : null;
            var button = AddKeypadKey(pad, key, fill, cell, 4, 17);
            if (key == "0") { Grid.SetColumnSpan(button, 2); button.Width = 2 * CalcKeySize + 6; cell++; }
            cell++;
        }
        _keypadScientific.ColumnDefinitions = new ColumnDefinitions("Auto,Auto,Auto");
        _keypadScientific.RowDefinitions = new RowDefinitions("Auto,Auto,Auto,Auto,Auto");
        for (int i = 0; i < ScientificKeys.Length; i++) AddKeypadKey(_keypadScientific, ScientificKeys[i], Look.InkA(0x1A), i, 3, 13);

        // The number, right-aligned and shrinking to fit; click it to copy.
        var fit = new Viewbox { Child = _keypadNumber, Stretch = Stretch.Uniform, StretchDirection = StretchDirection.DownOnly };
        var number = new NotchButton(fit, 0.98) { Height = 48, Margin = new Thickness(3, 0, 3, 2), Padding = new Thickness(8, 0), CornerRadius = new CornerRadius(Look.Pick(3, 12)) };
        fit.HorizontalAlignment = HorizontalAlignment.Right;
        number.Click += CopyCalcResult;
        _keypadPanel.Children.Add(number);
        _keypadPanel.Children.Add(new StackPanel { Orientation = Orientation.Horizontal, Children = { _keypadScientific, pad } });

        return new StackPanel { Children = { _calcScientificRow, _keypadPanel } };
    }

    NotchButton AddKeypadKey(Grid grid, string key, IBrush? fill, int cell, int columns, double fontSize)
    {
        var button = CalcKey(key, fill, CalcKeySize, CalcKeySize, fontSize, PressKeypad);
        Grid.SetColumn(button, cell % columns);
        Grid.SetRow(button, cell / columns);
        grid.Children.Add(button);
        _keypadKeys.Add((key, button, button.Rest, ((TextBlock)button.Child!).Foreground!, button.BorderBrush, button.BorderThickness));
        return button;
    }

    /// <summary>A round key (small corners in the instrument look); the accent ones carry the design's ink for the accent.</summary>
    static NotchButton CalcKey(string key, IBrush? fill, double width, double height, double fontSize, Action<string> press)
    {
        var button = NotchButton.Pill(fill);
        button.Label = KeyLabel(key);
        var label = (TextBlock)button.Child!;
        label.FontSize = fontSize;
        label.FontWeight = FontWeight.Normal;
        if (fill == Look.Accent) label.Foreground = Look.OnAccent;
        button.Width = width;
        button.Height = height;
        button.MinWidth = 0;
        button.Padding = default;
        button.Margin = new Thickness(3);
        button.CornerRadius = new CornerRadius(Look.Pick(3, height / 2));
        button.Click += () => press(key);
        return button;
    }

    /// <summary>Shows the calculator as its switches say: typed or keypad, with or without the scientific keys.</summary>
    void ShowCalculator()
    {
        bool keypad = _settings.CalculatorKeypad;
        _calcTyped.IsVisible = !keypad;
        _calcScientificRow.IsVisible = !keypad && _settings.CalculatorScientific;
        _keypadPanel.IsVisible = keypad;
        _keypadScientific.IsVisible = _settings.CalculatorScientific;
        if (!keypad) { OnCalcChanged(); return; }
        if (_tool == Tool.Calculator) EndTyping(); // nothing to type into
        ShowKeypad();
    }

    void SetCalculatorLayout(Action<AppSettings> change)
    {
        change(_settings);
        _settings.Save();
        ShowCalculator();
    }

    void PressKeypad(string key)
    {
        _keypad.Press(key);
        ShowKeypad();
    }

    void ShowKeypad()
    {
        _keypadNumber.Text = _keypad.Display.Replace('-', '−');
        _calcResult = _keypad.Error ? null : _keypad.Display;
        _calcHint.Text = _keypad.Error ? "" : L10n.T("Click the number to copy");
        string? lit = _keypad.ActiveOperator?.ToString();
        foreach (var (key, button, fill, ink, edge, edgeWidth) in _keypadKeys)
        {
            if (key == "C") button.Label = _keypad.ClearsAll ? "AC" : "C";
            bool on = key == lit; // inverted, with an accent ring so it also shows on light designs
            button.Rest = on ? Look.OnAccent : fill;
            ((TextBlock)button.Child!).Foreground = on ? Look.Accent : ink;
            button.BorderBrush = on ? Look.Accent : edge;
            button.BorderThickness = on ? new Thickness(2) : edgeWidth;
        }
    }

    /// <summary>A scientific key under the typed sum types its function in where the caret is.</summary>
    void InsertCalc(string key)
    {
        string text = _calcBox.Text ?? "", insert = TypedText(key);
        int at = Math.Clamp(_calcBox.CaretIndex, 0, text.Length);
        _calcBox.Text = text.Insert(at, insert);
        _calcBox.CaretIndex = at + insert.Length;
        if (_typing) _calcBox.Focus();
    }
}
