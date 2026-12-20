Ariadne - a free, fast Path of Exile 2 passive tree planner.

Run Ariadne. On first launch it downloads Grinding Gear Games' passive tree
export from GitHub (about 8 MB, needs internet once) and caches it under
%LOCALAPPDATA%\Ariadne\tree. Later launches start instantly and work offline.

Windows SmartScreen may warn because the program is unsigned:
click "More info" then "Run anyway".

Claude Code integration: the installer can register Ariadne as an MCP server
for Claude Code. To do it later, run:
  claude mcp add --scope user ariadne -- "<install folder>\Ariadne.exe" --mcp

This product isn't affiliated with or endorsed by Grinding Gear Games in any way.
