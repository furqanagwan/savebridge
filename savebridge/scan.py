"""Looks for malware in saves that come from someone else.

Three looks, because each sees what the others miss:

1. A save is data. None of its files may be a program, a script, an archive or a document,
   and none may have a Windows program hidden inside.
2. Some games, mostly Unity ones, rebuild the .NET objects that a save names. Known attacks
   name classes that start a program when they are rebuilt. An antivirus sees only names.
3. An antivirus looks at every file: the one that protects this PC, which Windows lets any
   program ask (AMSI). On GitHub, Microsoft Defender scans the community library.
"""

from __future__ import annotations

import ctypes
import os
import re
import subprocess
import sys
from pathlib import Path

# How the files begin that a save never is.
KINDS = (
    (b'MZ', 'a Windows program'),
    (b'\x7fELF', 'a Linux program'),
    (b'\xcf\xfa\xed\xfe', 'a Mac program'),
    (b'\xca\xfe\xba\xbe', 'a Java or Mac program'),
    (b'dex\n', 'an Android program'),
    (b'#!', 'a script'),
    (b'L\0\0\0\x01\x14\x02\0', 'a Windows shortcut'),
    (b'\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1', 'an installer or an Office document'),
    (b'%PDF', 'a PDF document'),
    (b'{\\rt', 'a text document'),
    (b'ITSF', 'a help file'),
    (b'PK\x03\x04', 'a ZIP archive'),
    (b'Rar!\x1a\x07', 'a RAR archive'),
    (b"7z\xbc\xaf'\x1c", 'a 7-Zip archive'),
    (b'MSCF', 'a CAB archive'),
)

# What the known chains are made of (ysoserial.net collects them). Spelled out as far as it
# takes to be sure that no class of a game has such a name.
DOTNET_ATTACKS = re.compile(
    rb'System\.(?:Diagnostics\.Process|DelegateSerializationHolder|Collections\.Generic\.ComparisonComparer'
    rb'|Windows\.(?:Data\.ObjectDataProvider|Forms\.AxHost|Markup\.Xaml)|Workflow\.ComponentModel|Activities\.'
    rb'|Runtime\.Remoting|Reflection\.(?:Assembly|MemberInfo|MethodInfo|RuntimeMethodInfo)|CodeDom\.Compiler'
    rb'|Management\.Automation|Configuration\.(?:Install\.|SettingsPropertyValue)|Data\.(?:DataSet|DataTable)'
    rb'|Resources\.Res(?:ourceSet|X)|Security\.(?:Claims\.|Principal\.|SecurityException)|IdentityModel\.'
    rb'|Web\.(?:UI\.|Security\.)|Drawing\.Design\.)'
    rb'|Microsoft\.(?:VisualStudio\.Text|IdentityModel\.Claims)|WinRT\.BaseActivationFactory')


def hidden(data: bytes) -> str | None:
    """What these bytes hold that has no place in a save, in words."""
    for start, kind in KINDS:
        if data.startswith(start):
            return kind
    at = data.find(b'MZ')
    while at >= 0:
        # A program says at byte 60 where its second signature is. Both by chance: one in billions.
        second = at + int.from_bytes(data[at + 60:at + 64], 'little')
        if second > at and data[second:second + 4] == b'PE\0\0':
            return 'a hidden Windows program'
        at = data.find(b'MZ', at + 1)
    # .NET writes names with one or two bytes per letter.
    if DOTNET_ATTACKS.search(data) or DOTNET_ATTACKS.search(data.replace(b'\0', b'')):
        return 'code that runs when a game loads it'
    return None


# ---- antivirus ---------------------------------------------------------------------

class Amsi:
    """The antivirus of this PC, asked through Windows' Antimalware Scan Interface."""
    name = "this PC's antivirus"

    def __init__(self) -> None:
        self.dll = ctypes.WinDLL('amsi')
        handle, text = ctypes.c_void_p, ctypes.c_wchar_p
        self.dll.AmsiInitialize.argtypes = [text, ctypes.POINTER(handle)]
        self.dll.AmsiScanBuffer.argtypes = [handle, ctypes.c_char_p, ctypes.c_ulong, text, handle,
                                            ctypes.POINTER(ctypes.c_int)]
        self.dll.AmsiUninitialize.argtypes = [handle]
        self.dll.AmsiUninitialize.restype = None
        self.context = handle()
        if self.dll.AmsiInitialize('Savebridge', ctypes.byref(self.context)):
            raise OSError('AMSI is not available')

    def __enter__(self) -> 'Amsi':
        return self

    def __exit__(self, *_) -> None:
        self.dll.AmsiUninitialize(self.context)

    def is_malware(self, name: str, data: bytes) -> bool:
        """OSError if no antivirus answers, for example because it is switched off."""
        result = ctypes.c_int()
        if data and self.dll.AmsiScanBuffer(self.context, data, len(data), name, None, ctypes.byref(result)):
            raise OSError('no antivirus answered')
        return result.value >= 32768


def ask_this_pc(files: dict[str, bytes]) -> list[str] | None:
    """The names of the ``files`` that this PC's antivirus calls malware, or None if it has none to ask."""
    if sys.platform != 'win32':
        return None
    try:
        with Amsi() as amsi:
            return [name for name, data in files.items() if amsi.is_malware(name, data)]
    except OSError:
        return None


def defender(folder: Path) -> dict[Path, str] | None:
    """What Microsoft Defender finds in ``folder``, and its names for it. None if it can't look."""
    program = Path(os.environ.get('ProgramFiles', ''), 'Windows Defender', 'MpCmdRun.exe')
    try:
        # Without "remediation" it only reports, and leaves the files alone.
        done = subprocess.run([program, '-Scan', '-ScanType', '3', '-File', folder, '-DisableRemediation'],
                              capture_output=True, text=True, errors='replace')
    except OSError:
        return None
    found, threat = {}, ''
    for line in done.stdout.splitlines():
        what, _, value = (words.strip() for words in line.partition(':'))
        if what == 'Threat':
            threat = value
        elif what in ('file', 'containerfile'):
            found[Path(value.partition('->')[0])] = threat
    # It ends with the same number when it finds something and when it fails.
    return found if bool(found) == bool(done.returncode) else None


def folder(path: Path) -> dict[Path, str]:
    """What an antivirus finds in ``path``, with a name for it. OSError if there is none to ask."""
    found = defender(path)
    if found is not None:
        return found
    found = {}
    for file in (p for p in path.rglob('*') if p.is_file()):
        bad = ask_this_pc({file.name: file.read_bytes()})
        if bad is None:
            raise OSError('there is no antivirus to ask')
        if bad:
            found[file] = 'malware'
    return found


# ---- all of it ----------------------------------------------------------------------

def check(files: dict[str, bytes]) -> list[str]:
    """Why these files are refused, one line each. Empty if nothing was found."""
    found = {name: f'contains {what}' for name, data in files.items() if (what := hidden(data))}
    for name in ask_this_pc(files) or ():
        found[name] = f'{Amsi.name} says it is malware'
    return [f'{name}: {why}' for name, why in found.items()]
