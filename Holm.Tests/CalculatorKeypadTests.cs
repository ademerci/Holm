namespace WinNotch.Tests;

public class CalculatorKeypadTests
{
    /// <summary>Presses the keys, separated by spaces ("1 2 + 3 ="), and returns the keypad.</summary>
    static CalculatorKeypad Press(string keys)
    {
        var keypad = new CalculatorKeypad();
        foreach (string key in keys.Split(' ', StringSplitOptions.RemoveEmptyEntries)) keypad.Press(key);
        return keypad;
    }

    static string Shows(string keys) => Press(keys).Display;

    [Theory]
    [InlineData("1 2 + 3 =", "15")]
    [InlineData("2 + 3 * 4 =", "14")]          // × before +
    [InlineData("2 * 3 + 4 =", "10")]
    [InlineData("1 0 - 4 / 2 =", "8")]
    [InlineData("2 ^ 1 0 =", "1024")]
    [InlineData("2 + 3 ^ 2 =", "11")]          // power before +
    [InlineData("3 + * 2 =", "6")]             // the second operator replaces the first
    [InlineData("0 0 1 . 5", "1.5")]
    [InlineData(". 5", "0.5")]
    [InlineData("1 . . 2", "1.2")]
    [InlineData("5 ± * 3 =", "-15")]
    [InlineData("5 * ± 3 =", "-15")]           // ± after an operator starts a negative number
    [InlineData("1 0 - ± 3 =", "13")]
    public void Works_like_a_phone_calculator(string keys, string expected) => Assert.Equal(expected, Shows(keys));

    [Theory]
    [InlineData("2 * 3 +", "6")]               // what can be worked out shows at once
    [InlineData("2 + 3 *", "3")]               // × binds tighter, so 2 + waits
    [InlineData("2 + 3 * 4 -", "14")]
    [InlineData("2 + 3 * 4 *", "12")]
    public void Shows_what_can_be_worked_out_so_far(string keys, string expected) => Assert.Equal(expected, Shows(keys));

    [Theory]
    [InlineData("2 + 3 = =", "8")]
    [InlineData("2 + 3 = = =", "11")]
    [InlineData("2 + 3 * 4 = =", "56")]        // repeats × 4
    [InlineData("5 - 2 = = =", "-1")]
    [InlineData("2 + =", "4")]                 // the shown number stands in for the missing one
    [InlineData("2 + 3 = 1 0 =", "13")]        // a new number takes the last step too
    public void Repeated_equals_repeats_the_last_step(string keys, string expected) => Assert.Equal(expected, Shows(keys));

    [Theory]
    [InlineData("2 * ( 3 + 4 ) =", "14")]
    [InlineData("( 1 + 2 ) * 3 =", "9")]
    [InlineData("2 ( 3 + 4 ) =", "14")]        // 2 ( is 2 × (
    [InlineData("2 * ( 3 + 4 =", "14")]        // = closes what's still open
    [InlineData("( ( 1 + 2 ) * ( 3 + 1 ) ) / 4 =", "3")]
    [InlineData("2 * ( 3 + 4 )", "7")]         // a closed bracket shows its value
    public void Brackets(string keys, string expected) => Assert.Equal(expected, Shows(keys));

    [Theory]
    [InlineData("5 0 + 1 0 %", "5")]           // 10 % of 50
    [InlineData("5 0 + 1 0 % =", "55")]
    [InlineData("8 0 - 2 5 % =", "60")]
    [InlineData("2 0 0 * 1 5 % =", "30")]
    [InlineData("1 5 %", "0.15")]
    public void Percent(string keys, string expected) => Assert.Equal(expected, Shows(keys));

    [Theory]
    [InlineData("1 6 √", "4")]
    [InlineData("3 x²", "9")]
    [InlineData("2 x³", "8")]
    [InlineData("3 ± x²", "9")]
    [InlineData("4 1/x", "0.25")]
    [InlineData("5 n!", "120")]
    [InlineData("0 n!", "1")]
    [InlineData("1 0 0 0 log", "3")]
    [InlineData("1 ln", "0")]
    [InlineData("0 cos", "1")]
    [InlineData("0 sin", "0")]
    [InlineData("0 tan", "0")]
    [InlineData("2 + 9 √ =", "5")]             // works on the number shown, inside the sum
    [InlineData("2 * π =", "6.28318530718")]
    [InlineData("e ln", "1")]
    public void Scientific_keys(string keys, string expected) => Assert.Equal(expected, Shows(keys));

    [Theory]
    [InlineData("9 / 0 =")]
    [InlineData("9 / 0 +")]                    // already in the in-between result
    [InlineData("4 ± √")]                      // no square root of a negative number
    [InlineData("0 1/x")]
    [InlineData("0 ln")]
    [InlineData("3 ± n!")]
    [InlineData("2 . 5 n!")]
    [InlineData("1 7 1 n!")]                   // too big
    [InlineData("1 0 ^ 4 0 0 =")]
    public void Errors(string keys)
    {
        var keypad = Press(keys);
        Assert.True(keypad.Error);
        Assert.Equal("Error", keypad.Display);
    }

    [Fact]
    public void After_an_error_only_a_number_or_clear_goes_on()
    {
        var keypad = Press("9 / 0 = + √ =");
        Assert.True(keypad.Error);
        keypad.Press("5");
        Assert.False(keypad.Error);
        Assert.Equal("5", keypad.Display);
        keypad.Press("+");
        keypad.Press("1");
        keypad.Press("=");
        Assert.Equal("6", keypad.Display);
    }

    [Fact]
    public void Clear_takes_the_typed_number_then_everything()
    {
        var keypad = Press("5 + 3");
        Assert.False(keypad.ClearsAll);
        keypad.Press("C");                     // C: only the 3
        Assert.Equal("0", keypad.Display);
        Assert.Equal('+', keypad.ActiveOperator);
        keypad.Press("4");
        keypad.Press("=");
        Assert.Equal("9", keypad.Display);
        Assert.True(keypad.ClearsAll);
        keypad.Press("C");                     // AC: everything, the repeat too
        keypad.Press("=");
        Assert.Equal("0", keypad.Display);
    }

    [Fact]
    public void The_operator_lights_up_until_the_next_number()
    {
        var keypad = Press("3 *");
        Assert.Equal('*', keypad.ActiveOperator);
        keypad.Press("-");
        Assert.Equal('-', keypad.ActiveOperator);
        keypad.Press("2");
        Assert.Null(keypad.ActiveOperator);
    }

    [Fact]
    public void Long_numbers_stop_at_twelve_digits() => Assert.Equal("123456789012", Shows("1 2 3 4 5 6 7 8 9 0 1 2 3 4"));
}
