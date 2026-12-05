# Installer languages not shipped with Inno Setup

These are the community ("unofficial") translations of the Inno Setup wizard, taken from
https://github.com/jrsoftware/issrc/tree/is-7_1_1/Files/Languages/Unofficial (Inno Setup 7.1.1).
Each file names its translators at the top. They are used by `../multron.iss`, so the installer
shows these languages too when Windows uses them.

Bengali, Hindi, Malay and Romanian were written for older Inno Setup versions. In those four files
the messages newer versions added are translated at the end of `[Messages]` (and `[CustomMessages]`
for Malay), under an "Added for Multron" comment; messages Inno Setup no longer knows were removed,
and the obsolete `TitleFontSize`/`CopyrightFontSize` lines are commented out. Romanian is
Windows-1250, Malay plain ASCII, Bengali and Hindi UTF-8 with a BOM; keep those encodings.

To update them, download the same files from the tag of the Inno Setup version that `release.yml` installs.
