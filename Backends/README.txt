BACKENDS
========
Every folder inside "Backends" is one option in HyperShade's Backend dropdown
(Dashboard > Backend). Drop in a new folder and it shows up next time you open
HyperShade or switch tabs.

HyperShade looks in two places and combines them:
  1. %LOCALAPPDATA%\HyperShade\Backends
  2. the "Backends" folder next to HyperShade.exe

Simple backend
--------------
Put a program (.exe) in the folder. HyperShade runs it when you press Launch Roblox
(2 seconds after Roblox is detected as running).
If the folder has several .exe files, the one named like the folder is used
(Backends\Foo\Foo.exe), otherwise the first one alphabetically.

Custom instructions (optional)
------------------------------
Add a file called backend.json to the folder. Every field is optional:

{
  "name": "My Backend",            // name shown in the dropdown (default: the folder name)
  "exe": "bin/tool.exe",           // program to run, relative to the folder or a full path
  "args": "--fast --profile \"a b\"",   // command line arguments
  "working_dir": "bin",            // working folder (default: the program's folder)
  "delay_secs": 5,                 // seconds to wait after Roblox is detected (default: 2)
  "wait_for_roblox": true          // wait until Roblox is running first (default: true)
}

(JSON does not allow comments - remove the // notes in your real file.)

A folder with no usable program, or a program that is HyperShade itself, is skipped.
ReShade and its effects are installed next to the selected backend's program.
