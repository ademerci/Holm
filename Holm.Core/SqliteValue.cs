using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace WinNotch;

/// <summary>
/// Reads one value from another app's SQLite file, read-only, with the SQLite the system already has: winsqlite3.dll
/// on Windows, libsqlite3.so.0 on Linux. No library of our own, and nothing is ever written.
/// </summary>
internal static class SqliteValue
{
    const int OK = 0, ROW = 100;
    const int OPEN_READONLY = 0x1, OPEN_URI = 0x40, OPEN_NOMUTEX = 0x8000;
    const int MaxValue = 64 * 1024;

    /// <summary>
    /// The text of <paramref name="column"/> in the first row where <paramref name="keyColumn"/> equals
    /// <paramref name="key"/>; null when the file, the table, the row or the native library is missing.
    /// </summary>
    public static string? Read(string path, string table, string keyColumn, string column, string key)
    {
        if (!File.Exists(path) || SecurityGuards.IsLink(path)) return null;
        if (!IsName(table) || !IsName(keyColumn) || !IsName(column)) return null;
        try
        {
            return OperatingSystem.IsWindows() ? ReadWith(Win.Api, path, table, keyColumn, column, key)
                 : OperatingSystem.IsLinux() ? ReadWith(Unix.Api, path, table, keyColumn, column, key)
                 : null;
        }
        catch (Exception ex) when (ex is DllNotFoundException or EntryPointNotFoundException or BadImageFormatException) { return null; }
    }

    static bool IsName(string name)
    {
        if (name.Length is 0 or > 64) return false;
        foreach (char c in name) if (!(char.IsAsciiLetterOrDigit(c) || c == '_')) return false;
        return true;
    }

    static string? ReadWith(Api api, string path, string table, string keyColumn, string column, string key)
    {
        // A file: URI so the path is taken as it is; mode=ro never creates or changes it.
        string uri = new Uri(Path.GetFullPath(path)).AbsoluteUri + "?mode=ro";
        if (api.Open(Utf8(uri), out IntPtr db, OPEN_READONLY | OPEN_URI | OPEN_NOMUTEX, IntPtr.Zero) != OK)
        {
            if (db != IntPtr.Zero) api.Close(db);
            return null;
        }
        try
        {
            api.BusyTimeout(db, 500); // the app may be writing right now
            if (api.Prepare(db, Utf8($"SELECT \"{column}\" FROM \"{table}\" WHERE \"{keyColumn}\" = ?1 LIMIT 1"), -1, out IntPtr statement, IntPtr.Zero) != OK)
                return null;
            try
            {
                byte[] keyBytes = Encoding.UTF8.GetBytes(key);
                if (api.BindText(statement, 1, keyBytes, keyBytes.Length, new IntPtr(-1)) != OK) return null; // SQLITE_TRANSIENT
                if (api.Step(statement) != ROW) return null;
                IntPtr data = api.ColumnBlob(statement, 0);
                int length = api.ColumnBytes(statement, 0);
                if (data == IntPtr.Zero || length <= 0 || length > MaxValue) return null;
                var bytes = new byte[length];
                Marshal.Copy(data, bytes, 0, length);
                return Encoding.UTF8.GetString(bytes);
            }
            finally { api.Finalize(statement); }
        }
        finally { api.Close(db); }
    }

    static byte[] Utf8(string s) => Encoding.UTF8.GetBytes(s + "\0");

    sealed record Api(
        OpenFn Open, CloseFn Close, BusyFn BusyTimeout, PrepareFn Prepare, BindFn BindText, StepFn Step,
        StepFn Finalize, BlobFn ColumnBlob, BytesFn ColumnBytes);

    delegate int OpenFn(byte[] filename, out IntPtr db, int flags, IntPtr vfs);
    delegate int CloseFn(IntPtr db);
    delegate int BusyFn(IntPtr db, int ms);
    delegate int PrepareFn(IntPtr db, byte[] sql, int bytes, out IntPtr statement, IntPtr tail);
    delegate int BindFn(IntPtr statement, int index, byte[] text, int bytes, IntPtr destructor);
    delegate int StepFn(IntPtr statement);
    delegate IntPtr BlobFn(IntPtr statement, int column);
    delegate int BytesFn(IntPtr statement, int column);

    static class Win
    {
        const string Lib = "winsqlite3";
        public static readonly Api Api = new(sqlite3_open_v2, sqlite3_close_v2, sqlite3_busy_timeout, sqlite3_prepare_v2, sqlite3_bind_text,
            sqlite3_step, sqlite3_finalize, sqlite3_column_blob, sqlite3_column_bytes);
        [DllImport(Lib), DefaultDllImportSearchPaths(DllImportSearchPath.System32)] static extern int sqlite3_open_v2(byte[] filename, out IntPtr db, int flags, IntPtr vfs);
        [DllImport(Lib), DefaultDllImportSearchPaths(DllImportSearchPath.System32)] static extern int sqlite3_close_v2(IntPtr db);
        [DllImport(Lib), DefaultDllImportSearchPaths(DllImportSearchPath.System32)] static extern int sqlite3_busy_timeout(IntPtr db, int ms);
        [DllImport(Lib), DefaultDllImportSearchPaths(DllImportSearchPath.System32)] static extern int sqlite3_prepare_v2(IntPtr db, byte[] sql, int bytes, out IntPtr statement, IntPtr tail);
        [DllImport(Lib), DefaultDllImportSearchPaths(DllImportSearchPath.System32)] static extern int sqlite3_bind_text(IntPtr statement, int index, byte[] text, int bytes, IntPtr destructor);
        [DllImport(Lib), DefaultDllImportSearchPaths(DllImportSearchPath.System32)] static extern int sqlite3_step(IntPtr statement);
        [DllImport(Lib), DefaultDllImportSearchPaths(DllImportSearchPath.System32)] static extern int sqlite3_finalize(IntPtr statement);
        [DllImport(Lib), DefaultDllImportSearchPaths(DllImportSearchPath.System32)] static extern IntPtr sqlite3_column_blob(IntPtr statement, int column);
        [DllImport(Lib), DefaultDllImportSearchPaths(DllImportSearchPath.System32)] static extern int sqlite3_column_bytes(IntPtr statement, int column);
    }

    static class Unix
    {
        const string Lib = "libsqlite3.so.0";
        public static readonly Api Api = new(sqlite3_open_v2, sqlite3_close_v2, sqlite3_busy_timeout, sqlite3_prepare_v2, sqlite3_bind_text,
            sqlite3_step, sqlite3_finalize, sqlite3_column_blob, sqlite3_column_bytes);
        [DllImport(Lib)] static extern int sqlite3_open_v2(byte[] filename, out IntPtr db, int flags, IntPtr vfs);
        [DllImport(Lib)] static extern int sqlite3_close_v2(IntPtr db);
        [DllImport(Lib)] static extern int sqlite3_busy_timeout(IntPtr db, int ms);
        [DllImport(Lib)] static extern int sqlite3_prepare_v2(IntPtr db, byte[] sql, int bytes, out IntPtr statement, IntPtr tail);
        [DllImport(Lib)] static extern int sqlite3_bind_text(IntPtr statement, int index, byte[] text, int bytes, IntPtr destructor);
        [DllImport(Lib)] static extern int sqlite3_step(IntPtr statement);
        [DllImport(Lib)] static extern int sqlite3_finalize(IntPtr statement);
        [DllImport(Lib)] static extern IntPtr sqlite3_column_blob(IntPtr statement, int column);
        [DllImport(Lib)] static extern int sqlite3_column_bytes(IntPtr statement, int column);
    }
}
