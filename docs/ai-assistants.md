# AI assistants

**English** · [Русский](ai-assistants.ru.md)

An assistant that knows the Model Context Protocol (MCP) can choose wallpapers for you and make new ones. You say "make me a
calm wallpaper with rain and a clock", and it builds the layers, looks at a picture of the result and saves it.

This is off until you turn it on.

## Connecting one

1. Open **Settings, AI assistants, Set up…** and turn on **Let AI assistants on this computer use WallKiln**.
2. If the assistant may use your pictures, add the folder they are in. It reads and writes files nowhere else.
3. Under **Connect one more** choose the program, give it a name if you like, and press **Make a key**. Each assistant gets a key of its own.
4. Claude Code, Codex and Gemini CLI get a command: run it in a terminal and start the assistant again. The key is in it, and is shown only this once:

   ```
   claude mcp add wallkiln --scope user --env WALLKILN_KEY=<key> -- "<path to wallkiln>" mcp
   codex mcp add wallkiln --env WALLKILN_KEY=<key> -- "<path to wallkiln>" mcp
   gemini mcp add --scope user --env WALLKILN_KEY=<key> wallkiln "<path to wallkiln>" mcp
   ```

   Other programs take settings instead. Most of them, such as Claude Desktop and Cline, read this form:

   ```json
   { "mcpServers": { "wallkiln": { "command": "<path to wallkiln>", "args": ["mcp"], "env": { "WALLKILN_KEY": "<key>" } } } }
   ```

ChatGPT itself, in the browser and as an app, connects only to servers on the internet, so it cannot use WallKiln; Codex from the same company can. DeepSeek
is a model: use it in a program that knows MCP and lets you choose the model, such as Cline.

An assistant that was connected before keys existed needs one too. Remove its old entry first, for Claude Code with `claude mcp remove wallkiln`.

The assistant's program must run on the same computer. It starts `wallkiln mcp` and talks to it through standard input and
output, so no network port is opened.

The same window, and the line **AI assistants** of Settings, show whether an assistant is connected: the name of its program and when it last used
WallKiln. It is connected as long as its program runs. Some start WallKiln only when they first need it.

**Disconnect** ends the connection at once; its program may connect again. **Revoke key** ends it for good, for this assistant only. Without a valid key
an assistant gets nothing, whatever it calls itself. Hover over its line to see what it calls itself and which program started it. WallKiln keeps only
a hash of each key. A harmful program that runs on your account could still read the key from the assistant's own settings.

Several assistants can be connected at once, or one in several windows. Each has a process and designs of its own, so they do not get in each other's
way. The library and the desktop are shared: when two put a wallpaper on the same screen, the last one stays.

WallKiln was tested with a small MCP client of its own. If an assistant does not connect, please
[say so](https://github.com/NickelFace/wallkiln/issues).

## What it can do

| Tool | What it does |
| --- | --- |
| `list_wallpapers` | Lists wallpapers, by words of the title or by type |
| `status` | Says what each screen shows |
| `wallpaper_settings`, `change_setting` | Reads and changes the settings of a wallpaper |
| `apply_wallpaper`, `stop_wallpaper` | Shows a wallpaper, takes it off |
| `import_file`, `export_wallpaper` | From and to the folders you allowed |
| `layer_reference` | Every type of layer with its fields, limits and samples |
| `start_design`, `get_design`, `change_design` | Begins a wallpaper, reads it, changes the whole of it |
| `add_layer`, `change_layer`, `remove_layer` | Layers |
| `set_keyframes` | Motion on the timeline |
| `add_file` | Copies a picture, video or font into the design |
| `design_picture` | A picture of any second of the design, and what its code said |
| `save_design` | Saves it to the library as a new wallpaper |

The fields of a layer are those of the [editor](editor.md). With the field `code` an assistant can write
[scripts](scripting.md). They run without files and network, like all code of wallpapers.

Pixel art works too: a picture can be a sheet of frames (`cols`, `rows`, `row`, `frame`, `fps`) with sharp pixels
(`pixel`) and mirroring (`flip`), and `sortY` draws what stands lower in front, as in a view from above.
`change_design` also takes `settings`, what other people may change without the editor; `bind` and `showWhen` of a layer connect
it to them. `loop` says how the keyframes play.
A layer takes a list `effects`; `layer_reference` names them with their values and limits.
A layer of the type `path` has `points`; `way` of another layer, `curve` of a text and `fromPath` of particles take its id.
Sound files added with `add_file` and listed in `sounds` of `change_design` can be played by code with
`engine.playSound`. Files that should play by themselves go in `files` of a layer of the type `music`.

## What it cannot do

- Let a page use the internet.
- Choose what a button of a wallpaper opens.
- Delete wallpapers, or change the ones you have. It changes a copy.
- Overwrite files when it exports.
- Turn itself on or add folders.

What an assistant reads here (titles, settings, pictures of designs) goes to the company that runs it, like everything else you
show it.
