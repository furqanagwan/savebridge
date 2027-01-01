# Third-party notices

## ooz (optional external executable)

Halo checkpoint decompression invokes [powzix/ooz](https://github.com/powzix/ooz)
as a separate CLI process. Copyright (C) 2016, Powzix; licensed under
GNU GPL version 3 or later. Its source code is not incorporated into the
Python package. `native/build_ooz.ps1` builds revision
`05038060aa68f9187ae9923b2388ca8db40e58d1` and retains its source in the
reported temporary directory, with an added `sys/stat.h` include for MSVC.
If distributing this optional executable, provide its corresponding source,
build instructions, notices, and the [GPL license](https://www.gnu.org/licenses/gpl-3.0.html).

## MandarinJuice

`savebridge/dsss.py` and `native/dsss_find.c` port the Capcom RE Engine DSSS
save encryption from [MandarinJuice](https://github.com/mi5hmash/MandarinJuice)
by mi5hmash, and `savebridge/games/re_engine.py` uses the per-game seed and ID
variant from its game profiles.

```
MIT License

Copyright (c) 2026 Michał Gębicki

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## KINGDOM HEARTS III save format

`savebridge/games/kh3.py` implements the KINGDOM HEARTS III PC save container
and key derivation as documented in the README of
[thirteenth-order/kh3-save-editor](https://github.com/thirteenth-order/kh3-save-editor)
(GPL-3.0). No code from that project is included; the format description, the
key table and mask, and the published test vector were used to write an
independent implementation.

## KINGDOM HEARTS HD 1.5+2.5 save format

`savebridge/games/kh1525.py` reads the PC save archives (entry layout, counts,
slot sizes and the XORed table head) as described by the reader in
[Xeeynamo/KingdomSaveEditor](https://github.com/Xeeynamo/KingdomSaveEditor)
(GPL-3.0). No code from that project is included.

The PS4 archive layout comes from the same reader.

## GPUI and the app's other libraries

The app is built with [GPUI](https://github.com/zed-industries/zed), Copyright
2022 - 2025 Zed Industries, Inc., licensed under the
[Apache License 2.0](https://www.apache.org/licenses/LICENSE-2.0).
`app/src/controls/text_input.rs` follows GPUI's `input` example, with changes.
The license texts of all libraries are in `LICENSES-LIBRARIES.txt` in each release.

## Python

Releases include [Python](https://www.python.org). Its license is
`converter/LICENSE.txt` in the release.

## Microsoft WebView2 loader

```
Copyright (C) Microsoft Corporation. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

   * Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.
   * Redistributions in binary form must reproduce the above
copyright notice, this list of conditions and the following disclaimer
in the documentation and/or other materials provided with the
distribution.
   * The name of Microsoft Corporation, or the names of its contributors 
may not be used to endorse or promote products derived from this
software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

## Xbox Live sign-in

`app/src/services/xbox_live.rs` follows the protocol as used by
[XboxAuthNet](https://github.com/AlphaBs/XboxAuthNet) (MIT). It contains no code from it.
