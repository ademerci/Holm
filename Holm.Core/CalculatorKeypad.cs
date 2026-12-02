using System;

namespace WinNotch;

/// <summary>
/// The calculator as a keypad, the way a phone calculator works (Settings › Start page): keys in, one number out.
/// 2 + 3 × 4 = is 14 (× before +), = again repeats the last step (× 4), 50 + 10 % adds 10 % of 50, and the
/// scientific keys work on the number shown. Brackets are worked out as they close. The sums go through
/// <see cref="Calculator.Evaluate"/>, so there is one parser and the same errors (÷ 0, √ of a negative number).
/// </summary>
internal sealed class CalculatorKeypad
{
    const int MaxDigits = 12; // Calculator.Format shows 12 significant digits

    string _expr = "";  // what waits for the number shown: numbers, operators and open brackets, ending in an operator or "("
    string? _repeat;    // the last operator and number, for = again ("*4")
    bool _given = true; // the number shown is part of the sum, not only an in-between result after an operator
    bool _typing;       // digits go onto the number shown

    public string Display { get; private set; } = "0";

    /// <summary>The last sum couldn't be worked out; a digit or AC starts again.</summary>
    public bool Error { get; private set; }

    /// <summary>The operator key to light up: it was the last key, so the next number goes with it.</summary>
    public char? ActiveOperator => !_given && _expr.Length > 0 && IsOperator(_expr[^1]) ? _expr[^1] : null;

    /// <summary>The clear key says "AC" (everything) unless a number is being typed, then "C" (just that number).</summary>
    public bool ClearsAll => !_typing;

    /// <summary>
    /// A key: "0"–"9", ".", "+", "-", "*", "/", "^", "=", "%", "±", "C", "(", ")", "π", "e",
    /// "√", "x²", "x³", "1/x", "sin", "cos", "tan", "ln", "log", "n!".
    /// </summary>
    public void Press(string key)
    {
        if (key == "C") { Clear(); return; }
        if (key.Length == 1 && (char.IsDigit(key[0]) || key[0] == '.')) { Type(key[0]); return; }
        if (Error) return;
        switch (key)
        {
            case "+" or "-" or "*" or "/" or "^": Operator(key[0]); break;
            case "=": Equals(); break;
            case "%": Percent(); break;
            case "±": Negate(); break;
            case "(": Open(); break;
            case ")": Close(); break;
            case "π": Take(Math.PI); break;
            case "e": Take(Math.E); break;
            default:
                string? sum = key switch
                {
                    "√" => $"sqrt({Display})",
                    "x²" => $"({Display})^2",
                    "x³" => $"({Display})^3",
                    "1/x" => $"1/({Display})",
                    "sin" or "cos" or "tan" or "ln" or "log" => $"{key}({Display})",
                    "n!" => $"({Display})!",
                    _ => null,
                };
                if (sum != null) Take(Calculator.Evaluate(sum));
                break;
        }
    }

    void Type(char c)
    {
        if (Error) Reset();
        if (!_typing) { Display = c == '.' ? "0." : c.ToString(); _typing = _given = true; return; }
        if (c == '.') { if (!Display.Contains('.')) Display += "."; return; }
        if (Display.Replace("-", "").Replace(".", "").Length >= MaxDigits) return;
        Display = Display switch { "0" => c.ToString(), "-0" => "-" + c, _ => Display + c };
    }

    void Operator(char op)
    {
        if (!_given)
        {
            if (_expr.Length > 0 && IsOperator(_expr[^1])) _expr = _expr[..^1] + op; // changed your mind: 3 + × is 3 ×
            return;
        }
        _expr += Display + op;
        _given = _typing = false;
        if (op == '^') return;
        // What can be worked out already shows: all of the bracket before + or −, only the last product before × or ÷.
        string level = _expr[(_expr.LastIndexOf('(') + 1)..^1];
        if (op is '*' or '/') level = level[(LastPlusOrMinus(level) + 1)..];
        Show(Calculator.Evaluate(level));
    }

    void Equals()
    {
        string sum;
        if (_expr.Length == 0)
        {
            if (_repeat == null) { _typing = false; return; }
            sum = Display + _repeat;
        }
        else
        {
            _repeat = IsOperator(_expr[^1]) ? _expr[^1] + Display : null;
            sum = _expr + Display + new string(')', _expr.Split('(').Length - 1); // brackets left open close here
        }
        _expr = "";
        Take(Calculator.Evaluate(sum));
    }

    /// <summary>A share of the number before + or − (50 + 10 % is 50 + 5), otherwise a hundredth (200 × 15 % is 200 × 0.15).</summary>
    void Percent()
    {
        if (Calculator.Evaluate(Display) is not { } value) return;
        double share = value / 100;
        if (_expr.Length > 0 && _expr[^1] is '+' or '-' && Calculator.Evaluate(_expr[(_expr.LastIndexOf('(') + 1)..^1]) is { } of)
            share *= of;
        Take(share);
    }

    void Negate()
    {
        if (!_given) { Display = "-0"; _typing = _given = true; return; } // after an operator: a negative number comes
        Display = Display.StartsWith('-') ? Display[1..] : "-" + Display;
    }

    void Open()
    {
        if (_given && (_typing || _expr.Length > 0)) _expr += Display + "*"; // 2 ( is 2 × (; a fresh 0 or a result doesn't count
        _expr += "(";
        Display = "0";
        _given = _typing = false;
    }

    void Close()
    {
        int open = _expr.LastIndexOf('(');
        if (open < 0) return;
        string inner = _expr[(open + 1)..] + Display;
        _expr = _expr[..open];
        Take(Calculator.Evaluate(inner));
    }

    void Clear()
    {
        if (ClearsAll) { Reset(); return; }
        Display = "0";
        _typing = false;
        _given = _expr.Length == 0; // the operator before lights up again
    }

    void Reset()
    {
        _expr = "";
        _repeat = null;
        _given = true;
        _typing = Error = false;
        Display = "0";
    }

    /// <summary>A worked-out number becomes the one shown and part of the sum.</summary>
    void Take(double? value)
    {
        _given = true;
        _typing = false;
        Show(value);
    }

    void Show(double? value)
    {
        if (value is not { } number) { Reset(); Error = true; Display = "Error"; return; }
        Display = Calculator.Format(number);
    }

    static bool IsOperator(char c) => c is '+' or '-' or '*' or '/' or '^';

    /// <summary>The last + or − between two numbers, not a sign ("2*-3") or an exponent ("1E-05"): -1 if none.</summary>
    static int LastPlusOrMinus(string s)
    {
        for (int i = s.Length - 1; i > 0; i--)
            if (s[i] is '+' or '-' && (char.IsDigit(s[i - 1]) || s[i - 1] == '.')) return i;
        return -1;
    }
}
