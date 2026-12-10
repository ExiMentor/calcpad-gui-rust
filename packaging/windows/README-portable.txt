CalcpadEng - portable Windows x64 edition
=========================================

Start calcpad-eng.exe. Nothing needs to be installed and no administrator
rights are needed. The CalcpadCE calculation engine is included (engine\).

Portable mode: settings and your own formulas are kept in the "data" folder
next to calcpad-eng.exe. Delete the "data" folder to keep them in your user
profile (%APPDATA%\calcpad-gui) instead, like the installed version does.

Symbolic algebra (#solve, #algebra blocks, the formula library's "Solve for")
needs Python 3 with SymPy on this computer:
    py -m pip install sympy
Everything else works without Python.

Licences: see the "licenses" folder. CalcpadEng is an independent project
based on CalcpadCE (https://github.com/imartincei/CalcpadCE) and is not
affiliated with or endorsed by the Calcpad developers (https://calcpad.eu/).
