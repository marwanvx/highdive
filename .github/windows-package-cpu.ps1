# Which functions of our programs use instructions a processor without AVX does not have (AVX, AVX2,
# FMA, BMI, LZCNT, MOVBE)? Only those chosen at run time after asking the processor may. This reads
# the code; it does not run it on such a processor. Needs the .pdb files of the release build.
# The compiler puts the jump table of a switch behind its function, and dumpbin reads that as code too.
$ErrorActionPreference = 'Stop'
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
$dumpbin = Get-ChildItem "$vs\VC\Tools\MSVC\*\bin\Hostx64\x64\dumpbin.exe" | Sort-Object FullName | Select-Object -Last 1
Add-Type @'
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text.RegularExpressions;
public static class Scan {
    static readonly Regex Newer = new Regex(
        @"^\s+([0-9A-F]{16}): (v(?!err|erw|mcall|mclear|mlaunch|mresume|mptr|mread|mwrite|mxoff|mxon|mfunc|mload|mrun|msave|mmcall)\w+|movbe|lzcnt|rorx|mulx|pdep|pext|bzhi|shlx|sarx|shrx|andn|bextr|blsi|blsr|blsmsk)\b");
    static readonly Regex Address = new Regex(@"^\s+([0-9A-F]{16}): ");
    public static readonly HashSet<string> Checked = new HashSet<string>();
    static byte[] exe;
    // The four bytes the program has in memory at this offset from its start, or -1.
    static long Word(long rva) {
        int pe = BitConverter.ToInt32(exe, 0x3C);
        int section = pe + 24 + BitConverter.ToUInt16(exe, pe + 20);
        for (int i = BitConverter.ToUInt16(exe, pe + 6); i > 0; i--, section += 40) {
            long into = rva - BitConverter.ToUInt32(exe, section + 12);
            if (into >= 0 && into + 4 <= BitConverter.ToUInt32(exe, section + 16)) return BitConverter.ToUInt32(exe, (int)(BitConverter.ToUInt32(exe, section + 20) + into));
        }
        return -1;
    }
    // A table entry is the offset of a place in its own function, and so is the one before or after it.
    static bool InJumpTable(long function, long address) {
        long entry = address & ~3L;
        Func<long, bool> points = at => { long to = Word(at); return to >= function && to < entry; };
        return points(entry) && (points(entry - 4) || points(entry + 4));
    }
    public static SortedDictionary<string, SortedSet<string>> Functions(string listing, string program) {
        exe = File.ReadAllBytes(program);
        long start = BitConverter.ToInt64(exe, BitConverter.ToInt32(exe, 0x3C) + 48);
        var found = new SortedDictionary<string, SortedSet<string>>();
        string function = "?";
        long begins = -1;
        foreach (var line in File.ReadLines(listing)) {
            if (line.Length > 1 && line[0] != ' ' && line[line.Length - 1] == ':') { function = line.Substring(0, line.Length - 1); begins = -1; continue; }
            if (begins < 0) {
                var first = Address.Match(line);
                if (first.Success) begins = long.Parse(first.Groups[1].Value, NumberStyles.HexNumber) - start;
            }
            // The compiler's own faster copy of a loop, behind its own check of the processor.
            if (line.Contains("__isa_available")) Checked.Add(function);
            var match = Newer.Match(line);
            if (!match.Success || InJumpTable(begins, long.Parse(match.Groups[1].Value, NumberStyles.HexNumber) - start)) continue;
            SortedSet<string> used;
            if (!found.TryGetValue(function, out used)) found[function] = used = new SortedSet<string>();
            used.Add(match.Groups[2].Value);
        }
        return found;
    }
}
'@
# Names that say which processor they are for. ring asks the processor before calling its AVX
# (aesni_gcm), BMI2 (mulx4x, sqrx8x) and ADX routines, whose names do not all say so.
$dispatched = 'avx|fma|bmi|_shani|sha_ni|skylake|haswell|hsw|_adx$|_mulx4x_|_sqrx8x_|__aesni_gcm_(en|de)crypt$'
$unexplained = 0
foreach ($program in 'highdive', 'highdive-ui', 'start-highdive') {
    # start-highdive has the C runtime inside, whose copy and search routines ask the processor too.
    $allowed = if ($program -eq 'start-highdive') { "$dispatched|^(memcpy|memmove|memset|wcslen|wcsnlen|strlen)$" } else { $dispatched }
    $listing = Join-Path $env:RUNNER_TEMP "$program.asm"
    & $dumpbin /nologo /disasm:nobytes "/out:$listing" "target\release\$program.exe" | Out-Null
    if ($LASTEXITCODE) { throw "dumpbin failed for $program" }
    $labels = (Select-String -Path $listing -Pattern '^\S.*:$' | Measure-Object).Count
    if ($labels -lt 100) { throw "$program has no symbols to name functions with ($labels)" }
    [Scan]::Checked.Clear()
    $found = [Scan]::Functions($listing, (Resolve-Path "target\release\$program.exe"))
    Write-Host "== $program.exe: $($found.Count) of $labels functions"
    foreach ($function in $found.Keys) {
        $chosen = $function -match $allowed -or [Scan]::Checked.Contains($function)
        if (-not $chosen) { $unexplained++ }
        Write-Host ("{0} {1}  [{2}]" -f $(if ($chosen) { 'ok  ' } else { 'WHY?' }), $function, ($found[$function] -join ' '))
    }
    Remove-Item $listing
}
if ($unexplained) { throw "$unexplained functions use newer instructions and are not named for a processor feature" }
