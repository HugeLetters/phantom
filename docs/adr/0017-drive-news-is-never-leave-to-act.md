# What the drive watch says is news, never leave to act

One module asks whether destinations can be reached and tells the engine what changed: by the system's mount events, and by a slow poll for what no event tells (a silent drive, a server, a permission, a folder deleted by hand). Its news only asks for a size check. Every look, start, write, move and trashing asks the drive itself.

**Why:** an answer is old once it's given. A look that trusted one would take every file on a drive that just went for deleted (#366, #773).

**Rejected:** a shared state everyone reads (needs a rule for how old it may be, at each reader). Mount events alone (a silent drive sends none). DiskArbitration (a new dependency for the same news). Free space in the same module (another question, at another pace).
