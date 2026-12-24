# Protocol recipes

The places a change touches, in order. Each step names a file and a symbol; what that code does
is in its own doc comment. The service states typed reasons and `client` words them
([ARCHITECTURE.md](../ARCHITECTURE.md), Principles). A new service setting has its own recipe,
[service/RECIPES.md](../service/RECIPES.md).

## A new message

A request and its answer: a `Request` variant, a `Response` variant, and the data between them.
The compiler lists what is left: `Service::handle` and the matches over `Action` have no `_` arm.

1. **The contract**, `proto/src/`: a variant of `Request` and one of `Response` (`request.rs`), each with a
   doc comment saying what the request does and what answers it, and the types they carry
   (in the module of their topic, parsed at the edge, as `FileName` is). A reason to refuse is a variant of `Refusal` or
   `TorrentRefusal` with its facts, never a sentence. A new torrent command is a variant of
   `TorrentCommand` with its arm in `TorrentCommand::action`; its `Action` has its field in
   `Actions` (`new`, `get`) and its row in `Action::ALL`.
2. **The rules**, when the service decides anything: `lifecycle` (`decide`, `answer` in
   `lifecycle/src/lib.rs` for a torrent's action), so the engine and the fake decide the same.
3. **The service**: the arm in `Service::handle` (`service/src/run.rs`); for a request the engine
   answers, a variant of `Message` (`service/src/engine/actor.rs`), its arm in the actor's loop and
   its method on `Engine` (`service/src/engine/mod.rs`).
4. **The client**: one method on `Client` (`client/src/lib.rs`) for the request; the words of each
   new refusal in `refusal` (`client/src/display/torrents.rs`) and the answers' words in `client/src/display/`. `client::connection`
   routes every request alike: add nothing there.
5. **The fake and the seam**, `gui/src/service/mod.rs`: a method of the `Service` trait, its
   `SocketService` body in `socket.rs` (a call of the `Client` method) and its `MemoryService`
   body in `memory.rs`, which calls the `lifecycle` code of step 2 and decides nothing itself.
6. **The CLI**, `cli/src/main.rs`, when a person can ask for it.

A new field of an existing message needs steps 1, 4 and, where it is read or filled, 3 and 5. It
carries no `serde(default)` for an older build: a client replaces a service of another build
(`proto::files::exe_id`).

Tests:

- The rule in `lifecycle`: a row of the machine's table (`lifecycle/src/lib.rs`, `lifecycle/src/samples.rs`
  for new `every!` samples).
- `proto/src/torrent.rs`: `every_action_is_in_all` covers a new `Action`; a new shape that travels
  oddly gets a round-trip test beside `a_refusal_travels_as_its_facts` (`refusal.rs`).
- `client/src/display/label_tests.rs`: a new `TorrentRefusal` in `every_answer_off`; a new `Refusal` in the
  `refusal` tests.
- The service: the engine against a real session (`service/src/engine/tests/`), the generated
  sequences (`service/src/engine/model_tests.rs`, `service/src/engine/race_tests.rs`), and an
  end-to-end test through `client` in `service/tests/` for a request that isn't the engine's.
- The app: a test against the fake in `gui/src/tests/`, and a step in `gui/src/tests/generated.rs`
  when it changes state.

Examples: [`8da3bda4`](https://github.com/HugeLetters/phantom/commit/8da3bda4) (#329) added the
`Moves`, `Clashes` and `FreeName` requests; [`5944be6c`](https://github.com/HugeLetters/phantom/commit/5944be6c)
(#171) added the Cancel check command through every layer; [`d76752d5`](https://github.com/HugeLetters/phantom/commit/d76752d5)
(#335) added Rename, an undoable command.
