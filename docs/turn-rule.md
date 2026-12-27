# When a turn is over

The rule for a message that a person sends while the agent works. Check every change of `crates/service/src/calls/queue.rs`, `calls/launch.rs`, `hub.rs` and `world.rs` against the table.

- **A** is the running turn.
- **B** is a message that a person sends into it.
- **C** is the next waiting prompt: a message, a workflow step, a reminder, "Continue where you left off".

## The rule

**A turn is over when it has ended and shed has said what became of every message that went into it. Until then the thread shows "Working". C starts only when the turn is over.**

There is one state for this, not a second kind of "idle". Everything that asks whether a thread is busy gets the right answer without knowing about B.

## Every state

| # | State | Shown as | What waits | Until | Then |
|---|---|---|---|---|---|
| 1 | Nothing runs, nothing is open | Idle or Failed | nothing | a prompt comes | 2 |
| 2 | C is on its way to the agent | Starting | everything else. No message can join | the turn of C begins | 3 |
| | | | | shed refuses C | 1, and the error is shown. A C from the queue waits again. One that was sent directly stays in the timeline and does not go back into the queue (#143) |
| | | | | the agent is gone | 1, C is never sent twice by itself |
| 3 | A runs, no message is open | Working | C | A ends | 1, and C goes |
| | | | | the person sends B into it, or presses "Send now" on C | 4. C joins A as a B |
| 4 | A runs, B is open | Working | C | `joined` | 3 |
| | | | | `failed` | 3, and B waits for the person |
| | | | | the person sends another message into it, or presses "Send now" on C | 4, with one more B. While shed has not confirmed the one before, it waits in the queue instead, and C goes first there |
| | | | | A ends first | 5 |
| | | | | the agent is gone | 1, B waits for the person, and C goes |
| | | | | the person presses Stop | the agent is stopped, 1. B and C wait for the person |
| 5 | A has ended, B is open | Working | C, workflows, moves, the usage limit, "done" notices | `joined` | 1, and C goes |
| | | | | `failed` | 1, B waits for the person, and C goes |
| | | | | `new_turn`, and the turn of B begins | 3 with the turn of B. C waits until that one is over |
| | | | | another turn begins, such as the one shed starts after a change of account | 4 |
| | | | | the agent is gone | 1, B waits for the person, and C goes |
| | | | | the person presses Stop | the agent is stopped, 1. B and C wait for the person |
| | | | | 2 minutes of silence | the service stops the agent and says so. When it is gone: 1, B waits for the person, and C goes |
| 6 | The agent asks something | Approval | as 3 or 4 | the answer | 3 or 4 |

**B waits for the person** means: it stays in the timeline, a line says that the agent did not get it or may not have got it, and it stands first in the queue with "Send now", "Edit" and "Remove". It is never sent again by itself.

**When the agent is stopped with B open,** the line in the thread says that it was stopped, and that work it still had in the background ended with it.

## The 2 minutes count only silence

They run only in state 5, while the service is connected to shed and the computer is awake. They start again with every sign that can bring word about B: a phase of the agent, its session, a change of account, a turn, the end of one, or word about another message. What shed's server measures by itself, such as memory, is no sign. Nor is the lane state: it changes every minute while background work runs.

| What shed does | What the service sees (shed 0.5.1) | The 2 minutes |
|---|---|---|
| Restarts the agent, for example after a stop | the end of the turn, `spawned`, `ready`, then the word about B | stand still from `spawned` to `ready`, and start again at each |
| Reads a long conversation again | nothing between `spawned` and `ready` | stand still for all of it |
| Changes the account | `account`, then the same as a restart | the same |
| Meets a usage limit | shed does not hold B. It starts it at once, or changes the account first. Then `new_turn` can come long before the turn of B | the same. B is open until its turn begins |
| Loses the connection to the service, or the service restarts | nothing | start again once shed is connected |
| Nothing, because the computer slept, however short | nothing | start again when it is awake |
| Hangs after the agent is ready | nothing | run |
| Hangs while the agent starts or reads its conversation | nothing after `spawned` | stand still: this looks the same as a long conversation. The thread stays "Working", and the person can press Stop. After 2 minutes a line in the thread says that it is still loading |

## Special cases

- **B is being handed over and shed has not confirmed it:** it counts as open. When shed refuses it, it goes back to where it came from. When shed does not answer, nobody knows, so it stays open.
- **A hit the usage limit or failed:** that is kept, and shown when the turn is over. When the turn of B begins, how that one ends counts. A limit that resets while B is open is remembered, and the thread goes on once.
- **The person presses Stop after A hit the usage limit:** the limit stays shown, and a workflow keeps waiting for it. The thread does not go on by itself when the limit resets, only when the person says so.
- **shed refuses a stop:** the thread stands as if nobody had pressed it. What came meanwhile counts.
- **The agent is gone before shed confirmed C:** the turn ends the way the agent did, so a failed step fails its workflow. When shed can't say whether the agent is gone, the service asks again.
- **Two messages that both came too late:** shed starts both turns one after the other. The thread is over when the last one has ended.
- **The agent is gone while B is still being handed over:** the next agent gets a terminal name that was never used, so a late B can't reach it.
- **The service restarts:** the state is saved, with the number of turns that still have to end, and the thread is still "Working", so it asks shed what happened meanwhile.
- **"Send now" on C:** while A runs, C joins it as a B. When A has ended and B is open, C goes first in the queue. The turn is not stopped in either case. An agent that takes no messages into a turn is stopped, and C goes next (#142).
- **"Send now" on a workflow step:** it goes first in the queue. It is never B.
- **A step of a workflow that still waits in the queue** has not run, so the workflow waits. A step is known by its name, not by its words, so a message of the person with the same words does not count.
- **An agent that does not state that it tells what became of a message** takes none into its turn. It waits as C.

## Why the service stops the agent

Only when the agent is gone is it certain that B can't come later and cross with C. shed answers within 30 seconds after the end of a turn (the page about steering in the docs of shed says so), so 2 minutes of silence mean that its bridge hangs. Right before the stop the service looks once more, and a sign that came meanwhile calls it off. The next prompt starts the agent again in the same conversation.

## Seen with real agents

On 27 December 2026 with shed 0.5.1, Claude (adapter 0.119.2) and Codex (2.13.0), in a shed server of its own. Both behaved the same.

| Case | What shed said |
|---|---|
| B while a command runs | `joined` within 0.02 s. No turn of its own, one end |
| B just too late | the end, then `new_turn` and the turn of B at once |
| B, then a stop | `joined`, then the end (`cancelled`) |
| A stop, then B | the end (`cancelled`), then `new_turn` and the turn of B |
| The agent is frozen, B1, a stop, B2 | after 5 s the end and `failed` for B1, then `spawned`, `ready` 1 to 2 s later, `new_turn` and the turn of B2 |

`failed` came after the end here, in the same moment. Every message got exactly one outcome.

Not seen, only read in the code of shed: a change of account, a usage limit, and a conversation that takes long to read.
