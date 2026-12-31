# When a turn is over

The rule for a message that a person sends while the agent works. Check every change of `crates/service/src/calls/queue.rs`, `calls/launch.rs`, `hub.rs` and `world.rs` against the table.

- **A** is the running turn.
- **B** is a message that a person sends into it, a scheduled task that is set to join a running turn, or an urgent message of an agent.
- **C** is the next waiting prompt: a message, the prompt of a scheduled task, "Continue where you left off".

## The rule

**A turn is over when it has ended and shed has said what became of every message that went into it. Until then the thread shows "Working". C starts only when the turn is over.**

There is one state for this, not a second kind of "idle". Everything that asks whether a thread is busy gets the right answer without knowing about B.

## Every state

| # | State | Shown as | What waits | Until | Then |
|---|---|---|---|---|---|
| 1 | Nothing runs, nothing is open | Idle or Failed | nothing | a prompt comes | 2 |
| 2 | C is on its way to the agent | Starting | everything else. No message can join | the turn of C begins | 3 |
| | | | | shed refuses C | 1, and the error is shown. C waits again, first in the queue, with its files and also when it was sent directly. It leaves the timeline, and goes when the person says so |
| | | | | nobody can know whether shed got C | 1, and the error is shown. A C that was sent directly stays in the timeline. One from the queue waits there again, and leaves it when the turn of C begins after all |
| | | | | the agent is gone | 1, C is never sent twice by itself |
| | | | | the person presses Stop | 1, and the thread says that it was stopped before the agent started. What else is queued waits for the person |
| 3 | A runs, no message is open | Working | C | A ends | 1, and C goes |
| | | | | the person sends B into it, or presses "Send now" on C | 4. C joins A as a B |
| | | | | the agent is found gone | 1, and C goes |
| | | | | the person presses Stop | the turn is ended, 1. C waits for the person |
| 4 | A runs, B is open | Working | C | `joined` | 3 |
| | | | | `failed` | 3, and B waits for the person |
| | | | | the person sends another message into it, or presses "Send now" on C | 4, with one more B. While shed has not confirmed the one before, it waits in the queue instead, and C goes first there |
| | | | | A ends first | 5 |
| | | | | the agent is gone | 1, B waits for the person, and C goes |
| | | | | the person presses Stop | the agent is stopped, 1. B and C wait for the person |
| 5 | A has ended, B is open | Working | C, moves, the usage limit, "done" notices | `joined` | 1, and C goes |
| | | | | `failed` | 1, B waits for the person, and C goes |
| | | | | `new_turn`, and the turn of B begins | 3 with the turn of B. C waits until that one is over |
| | | | | another turn begins, such as the one shed starts after a change of account | 4 |
| | | | | the agent is gone | 1, B waits for the person, and C goes |
| | | | | the person presses Stop | the agent is stopped, 1. B and C wait for the person |
| | | | | 2 minutes of silence | the service stops the agent and says so. When it is gone: 1, B waits for the person, and C goes |
| 6 | The agent asks something | Approval | as 3 or 4 | the answer | 3 or 4 |

**B waits for the person** means: it stays in the timeline, a line says that the agent did not get it or may not have got it, and it stands first in the queue with "Send now", "Edit" and "Remove". It is never sent again by itself.

**When the agent is stopped with B open,** the line in the thread says that it was stopped, and that work it still had in the background ended with it.

## Stop

**The tap on Stop writes one mark, in one save, on the thread and on every helper of it that works: this stop is meant for the turn that runs now. While a thread has a mark, nothing in it starts by itself and nothing joins by itself: no C, no task, no going on after a usage limit, no news of a pull request. Its agent gets no new helper, here or on another computer.** What the agent does meanwhile is taken in as it is.

The mark goes in three ways only: shed refuses that stop, the turn is over by the rule above, also when its agent was killed or is gone, or the person goes on. They do that with a new turn, or, when no answer is awaited any more, with a message into the turn or "Send now". When the turn is over, the answer decides about the queue by the table below. A mark is saved, so it is there after a restart. One without an answer then counts as a stop that had none.

shed is asked to cancel the turn, or to end the agent when B is open or the agent is starting.

| shed's answer | What becomes of the turn | What was queued up to the answer | What is queued after the answer |
|---|---|---|---|
| Taken, or the agent is gone | it ends as stopped | waits for the person | goes |
| Refused, or shed was not reached, or could not say whether the agent is there | it goes on, as if nobody had pressed Stop | goes | goes |
| None | it goes on, and the stop stays asked | waits for the person | waits for the person as well, also a message of the person. Only what is queued after the end of the turn goes |

- **Who asked for the stop** is saved on its mark. A stop from another agent holds the same work as a stop from the person. The thread remembers who stopped that turn after the mark is settled, so a late call from its agent still cannot start work or send a message. The person going on or a new turn lets the agent work again. Putting a thread away is no stop. An older mark without a source holds the same work unless it was for silence. Nobody knows who asked for it, so the agent hears only "This turn was stopped".
- **Two stops never mix:** each tap has a mark of its own. A mark whose answer is still awaited stays. Of the others the last one of each kind is enough, so many stops for silence never push out the one of the person. A refusal takes only its own mark away, and a stop that finds its mark gone asks shed nothing. So a turn that the person begins after the tap is never hit.
- **The agent has helpers:** shed is asked for it and for each helper at the same time, and each answer settles only the thread it is for. A helper that shed does not stop goes on, and the person is told which one.
- **An agent wants to start or message another one:** the service looks for a mark when that begins and again right before it happens, since preparing a folder or asking another computer takes time. When the turn was stopped in between, it does not happen, also when the mark is gone again because the agent was killed. Work that had just started on another computer is stopped there, but only in the turn that was started: `thread_start` names that turn, and `thread_stop` with that name does nothing to a later one. When that turn is over, the stop fails, or the other computer is older and names no turn, nothing is stopped there and the agent hears which thread it is. `thread_stop` refuses a name that is no number above 0, and takes only a missing one for "whatever runs".
- **Every end of a turn settles its marks,** when no answer is awaited any more: a turn that ran, one that failed before its agent had the prompt, a thread that has arrived from another computer, and what a restart cut short. `Record::ends` is the only place that ends a turn.
- **The turn ends by itself while the answer is awaited:** how it ended is kept: done, failed or at its usage limit. The answer only decides what goes on, by the same table. Each mark remembers the turn of its own thread at the tap. If shed starts another turn before the answer comes, the queue is still held as above, but the stop does not belong to that later turn. Its agent is still refused while the mark is there, since the answer may have reached the later turn, and it hears that a stop is not settled yet. An older mark without a turn uses the one current when it is settled.
- **The turn ends after a stop that had no answer:** the stop is settled as if it was taken. What waits goes only when the person says so.
- **The person presses Stop again:** shed is asked again, and the new answer settles it. When that is a refusal and the stop before had no answer, that one stays asked.
- **The person presses "Send now" on C, or sends a message into the turn, after a stop that had no answer:** that is the person's word, so the stop is no longer asked and the queue goes on.
- **The agent is starting:** the same table. A turn that ends as stopped says "Stopped before the agent started". Without an answer, a prompt that the agent does not have yet is not given to it, and the turn ends as stopped.
- **The service restarts before the answer:** the stop counts as one that had no answer.
- **The database refuses to save that a stop is asked:** shed is not asked, and nothing changes.
- **The 2 minutes are over:** the service asks for the stop. It is settled in the same way, only that C does not wait for the person.

**A message on its way into A** finds its place before anything starts by itself: it is with the agent, or at the end or the front of the queue, or it begins a turn. So when A ends and shed then says that the agent is gone, B goes first, then C. When the person pressed Stop while B was on its way, B stands first in the queue and waits for the person like C, unless the stop is refused.

## A command that outlives the turn

An agent can leave a command running and end its turn. For everything that starts, the thread is in state 1: a message of the person, another agent or a task goes out at once. **For everybody who waits for it, it is not done:** it is shown under Working, and "done" is told only when no command is left that will end. `Thread::stage` says so, and `status` stays `idle`.

- **The end of the turn is kept back** (`left.owed`) until shed says what the agent left running, 2 seconds at most. Then it waits for the command, and 15 seconds more for the agent to go on. When a turn begins, that end is forgotten, but not the command: shed does not list it again, so the service itself looks whether it still runs, and the thread waits for it again after that turn. A turn that failed, was stopped or ran into the usage limit is told at once.
- **An agent that goes on by itself** is told of by shed only through its words and its tools, with no beginning and no end of a turn. So it works from the first of them until 60 seconds pass without another one. A tool that runs counts for 4 hours at most. A thread that was done already is at work again, and is told done once more after it. When it asks the person meanwhile, it goes on with the answer. When Claude makes its conversation shorter by itself, that does not count.
- **When its agent waits for another thread** with `thread_read`, `thread_send` or `delegate`, here or on a linked computer, the call itself counts as work, even before shed reports the tool. Each wait keeps the agent at work until the answer or the end of the call. The 60 seconds of quiet count from the last answer, also after a restart. Open calls do not survive a restart. A wait belongs to the turn or the work after it that asked. It ends if that turn ends, another begins, the agent goes away, its client stops waiting or it is stopped. The answer names the person or another agent only when the stop says who asked.
- **A command does not count** when it or something below it listens on a port for 30 seconds, when the person said "Do not wait for this", or when it has run for 4 hours. It is still shown. After 1 hour of waiting the person is told once that it still runs. When another command beside it gets that old too, nothing more is told.
- **Put away meanwhile:** the command goes on. The thread stays settled, also when the agent goes on by itself, and comes back when that fails, needs the person or reaches the usage limit. Outside a turn shed tells of no failure and no limit, so there only a question or the end of the agent brings it back.
- **Stop** in this state ends the agent with everything it left running, and is told like the stop of a turn. On a cloud machine that ends the machine too, once its commits are back, since shed can stop such an agent in no other way. It reaches the helpers that wait in this way too.
- **What would end the command is refused** as during a turn: moving or archiving the thread, restarting its agent, and work on its branch or folder. The effort and the access are changed when the agent takes that without a restart.
- **After a restart of the service** shed is asked once for every thread that was in this state. When the agent is gone, nobody waits for its commands.
- **An older shed** says nothing of it, and the thread is done with its turn.

## A change made during a turn

The person can change the effort, the access, the control thread, the session, the agent, the project of a thread, restart its agent or archive it while its agent works. **What the agent can take inside the turn is changed at once; shed says whether it can. The rest is kept on the thread (`kept`), one of each kind, and made when the turn is over by the rule above, before anything else starts.** `make_kept` does it, and every door of the table below asks it first.

- It is no message and starts no turn. After Stop, a failure or a lost agent it is made too, since the turn is over.
- The order: project, agent, new session, restart, effort, access, control thread, archive. A thread that is archived this way sends nothing that waits.
- While a command still has to end, a change waits for that as well. A message of the person goes before it then. The effort and the access go along when the agent takes them without a restart, since that would end the command.
- **Chosen while the agent is still being prepared for a turn,** the effort and the access count for that turn, as long as it has not got its prompt. What comes later is tried once more when the turn begins.
- **While a change has to be made nothing starts:** a message waits in the queue, and a planned move waits too.
- What is refused is said in the thread and let go. While shed is not reached it waits on, and any other failure is tried again for a minute. **Less access is never let go:** an agent that cannot take it is ended, and the next one begins with it, unless a command of it still runs or it works on a cloud machine, which would end with it. Then the message goes, and the thread goes on saying that the agent has full access. At the end of the turn it is tried once more, and when that fails too, the thread says that it was not done and goes on. A mode that the person picks later stays, and so does "Ask first". "Ask first" is shown when the agent really asks.
- Whatever begins from the thread during the turn, such as a copy or a helper, gets the smaller access already.
- **Before the access or the mode of an agent is changed,** the choice is saved (`told`), and it stays until shed reports exactly that. As long as nobody knows what the agent may do, its thread counts as the worse on both sides: as full access for what it gets, as "ask first" for what it sends. The thread gets full access only when the agent took it. Until then one of the two choices stays kept, so a stop of the service or a choice that is taken back never leaves an agent with more than its thread says.
- **A message of an agent or a link that has to ask first reaches no agent that acts without asking.** Such a sender writes to no thread that has full access, gets it after its turn, or may still have it. What a message may do is saved with it (`right`): `person`, `full` or `asks`; one without it has to ask first.
  - Every message goes through one door (`calls/door.rs`), under the same lock as each change of access or mode. The door looks at the turn and at what was chosen since, and lowers the right of a sender here that has to ask first by now. For a message that has to ask first it then asks shed what the agent has. It goes only when the agent asks (or may do nothing) and is in the mode `default`, `plan` or `read-only`. Any other mode, also one with a new name, and no answer mean that it waits.
  - Such a message waits for the person, and goes by itself again when the agent asks first. The thread says so once, and that "Send now" lets it go. A person who sends a message is not asked about it again.
  - A turn with such a message in it is marked (`guest`). Full access, or a mode that does not ask, counts only after that turn.
  - A task that such an agent made does not run in a thread with full access, and says so.
  - The words of such an agent go to another computer under a name that only a service with this door knows. An older one does not take them, and the agent is told to have it updated.
  - What was said before stays in the conversation when a thread gets full access, and so do the answers of helpers that come later. The thread says that when full access is chosen.
- A message waits only shortly for somebody who changes the agent just now. Then it keeps its place in the queue and is tried again.
- What the service itself tells an agent is no message of another one: that a helper is done, by its title, and the news for the control thread. News quotes no message.
- An effort belongs to the agent that was chosen when it was kept. What the person changes at once takes the place of a kept change of its kind.
- It is taken off after it was made. When the service stops right in between, it is made once more, which changes nothing.

## Who may start a turn

What a person sends starts at once when no turn runs. **Everything that starts by itself asks first whether the thread is held back, and whether its reason still holds, under the same lock that takes the prompt.** The thread is held back while it has the mark of a stop or a message is on its way. All of them ask `held_back`, and what an agent does for itself asks `still`.

| What starts by itself | Its door | While the thread is held back |
|---|---|---|
| C after the end of a turn, after a stop is settled, after a start of the service, and after a thread arrived from another computer | `send_due` | it stays in the queue |
| A scheduled task or a web hook in its own thread | `send_when`, when the task still wants it | it is queued, before shed is asked anything. It joins no turn whose stop is asked |
| A message of another agent, or of an app outside | `accept_itself` | it is queued |
| "Continue where you left off" after a usage limit | `accept_itself`, when the thread is still at its limit, due and not stopped | nothing is sent. The service looks again |
| News for the control thread | `accept_itself`, when `step` or `step_between` still has the same news for it. The second one is asked at the end of every turn, before `send_due`. It lets the news go before a message of an agent, a task or an app, never before one of the person, and never twice in a row while a message waits | nothing is sent. The news stays on its list |
| News of a pull request | `send_due`. It is queued together with what was seen, in one save, when the thread still watches the same one | nothing is queued or noted. The next look tells it |
| News of the agents that work for it, on this computer and on others | `tells_helpers`, which notes in one save that it was told and queues it for `send_due`. It is asked at the end of every turn, after the news for the control thread and before `send_due`, and at rest. It never goes before a message of the person, and never twice in a row while a message waits | nothing is told or noted. After a stop it is told only when the person goes on |
| A move to another computer that was planned for the end of the turn | `claim`, when the move is still planned | nothing moves. The service looks again. After a stop that was taken or had no answer the thread stays here and says so |

**What one sender sends keeps its order.** A sender is an agent, a scheduled task, an app outside or another computer. While something of the same sender waits in the queue, its next message goes behind that, and it neither starts a turn nor joins one before it. When no turn runs, the queue then goes on with the first prompt that is free. That is so after the usage limit ended a turn, where a message starts a new turn as before, only the older one first. When what waits is held for the person, the later one waits as well, and the thread says so. It goes by itself as soon as the person sends or removes the one before it. Messages of different senders go past each other, and what the person sends has no such order. A message that waited before this rule was there has no sender written down, and an older version forgets it, so those can still be passed. A message that is in the queue counts as sent: when the older one then cannot start, the log says so, and a thread that would stay at its usage limit says that a message waits. `send_due` does that for everyone who asks it.

**What agents of this computer sent goes together.** When the next prompt that may go is a message of an agent, every other message of an agent that may go now goes with it: the oldest first, each with its sender and time, in one prompt. A single one gets its sender and time as well. `put_together` makes one of them in one save, right before `begin` takes it, so a restart in between finds either all of them or the one. What a person, a task, an app or another computer sent stays as it is, and so does news. A message before which something of its sender is held stays behind, and so does a command such as `/compact`. When a person sends a waiting message by hand while nothing runs, or goes on after a stop, that one goes alone and as it is, and the rest goes together after its turn. One that the person sends by hand and that cannot join the turn goes next, together with the others. When the agent did not get the prompt, it waits again as one, and what any of its senders sends later goes after it. An older version forgets who its senders were, so there a later one can pass it.

**An urgent message of an agent is a B.** `send_urgent` lets it into the running turn by the same door as a scheduled task: not while a stop is asked, not before something of the same sender that waits, and only when the agent takes messages into a turn. Otherwise it is an ordinary message, but when shed cannot be asked first, or refuses it, the sender gets that error and nothing waits. Only the control thread may send one, and an agent and the threads it started, both ways; for everyone else it is an ordinary message, and the answer says so. A linked computer and an app outside have none. For a thread on another computer it is an ordinary message too. The answer says what became of it: it joined, waits, came back because the agent went away, or shed did not say. One sender gets at most 3 into one turn, counted in the save that lets it in. It takes no hold away and ends no command. It names its sender and time in the timeline.

A new thread has nothing to hold back: a side chat, the work an agent hands to another one, a task with a new thread each time. An answer to an agent's tool call is no prompt.

## Who may take a hold away

**Whoever set a hold takes it away, or the person does. A turn that starts by itself takes away none.** So what the person stopped stays stopped, however many tasks and messages of other agents run in the thread in between. What is queued after the stop is not held and goes past it, unless something of the same sender is held there.

"The person goes on" means: they send a message, also one that waits for the end of the turn, press "Send now" or Resume, or choose to go on after a usage limit, now or at its reset. That takes the hold from everything that waits. One case differs: while a stop had no answer and the turn still runs, a message that waits for the end of the turn settles nothing, so it is held with the rest when the turn ends. Only one that goes into the turn, or "Send now", settles that stop.

| Hold | Set by | Taken away by |
|---|---|---|
| `rests` on a waiting prompt: it was queued when the thread was stopped | a stop that was taken or had no answer; shed not taking a prompt; the service stopping while a prompt was on its way | the person goes on |
| `by_hand` on a waiting prompt: the agent may have it already, or it was meant for another computer | the agent being gone with B open; shed saying that B did not get into the turn (`failed`); a move that did not happen | "Send now" or Resume on that prompt |
| `parked` on the thread: it neither moves nor goes on after a usage limit | a stop that was taken or had no answer | the person goes on, or plans a move |
| `left` on an agent elsewhere, and `rests` on what its thread still has to be told: nothing of it is told here | a stop that was taken or had no answer | the person goes on |
| `rested`, the number of the last stop: nothing is told of an agent on this computer that worked for it before that, also not of its later turns | a stop that was taken or had no answer | the person goes on |
| `asked`: the marks of the stops that are meant for the turn | Stop, and the 2 minutes | a refusal, only its own; the end of the turn; a turn that the person begins; a message of the person that goes into the turn, or "Send now", unless an answer is still awaited |
| `going`: a move is planned | the person | a message of the person, also one that goes into the turn; "stay here"; the move itself. When it can't move, its words stay in the queue and a note says why |

`due` is no hold. It only says that the last turn ended in a way that lets the next prompt go. A prompt that only waits for an older one of its sender has no hold either. An older service wrote one hold for the whole thread, `halted`. It is read as `rests` on everything that waits, and so is a queue that such a service left without any sign of why it waits. A time that the person chose for going on after a usage limit still counts.

Each waiting prompt has a `key` that never changes while it waits. It is found again by that and never by its words or its place, so two with the same words are not mixed up, and an app that shows an older list never hits another message. A message that went out and comes back, because nobody knows whether it arrived, is a new entry with a new key. Whoever still asks for the old one hears that it is no longer waiting. With an older app or an older service only the place is known, and that counts then: when the queue changed meanwhile, the wrong message can be hit, as before.

**A scheduled task comes by itself.** One that would begin a turn while a stop is asked, or while a message looks for its place, is C and waits in the queue. One that is set to join joins the running turn as B, but not while a stop is asked: then it is C as well.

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
- **The person presses Stop after A hit the usage limit:** the limit stays shown. When the stop is taken or has no answer, the thread does not go on by itself when the limit resets, only when the person says so.
- **shed says that the agent is gone, and no exit comes:** whoever finds that ends the turn: a stop, "Send now", a message sent into the turn, also when it goes away during an upload, and the 2 minutes. The message that found it goes first, then C.
- **The agent is gone before shed confirmed C:** the turn ends the way the agent did. When shed can't say whether the agent is gone, the service asks again.
- **Two messages that both came too late:** shed starts both turns one after the other. The thread is over when the last one has ended.
- **The agent is gone while B is still being handed over:** the next agent gets a terminal name that was never used, so a late B can't reach it.
- **An agent that works for it ends, fails or needs the person:** that is saved as a line with the change itself, on the thread of that agent. All lines that wait become one message, which is a C: it never joins a turn. The lines leave their list in the save that queues the message, so a restart loses none and tells none twice. At rest it comes 15 seconds after the first line, so that agents that end together make one message, and a question or a usage limit only after a minute. What the agent of the thread waited for or read itself is not told, unless its call was cut off before the answer or its turn was over by then, and neither is a stop that came from it or from a stop of the thread. While the thread failed or is at its usage limit, the lines wait, and they do not keep it from moving to another computer: they go along as a note that the person sees there. The agent there gets them only when the move brings a message that it goes on with. A message with news that a stop met before the agent had it waits for the person like every other line (#197).
- **It goes on again and again because of its agents:** after 30 turns in a row that began with such news and nothing else, the news waits and the thread says so. Any other message lets it go on, but not one of an agent that works for it here, and not the news for the control thread: those leave the count as it is.
- **Eight helpers:** an agent can have at most eight helpers start to work at once. What was promised before goes on beside them: a message that waited in the queue of a helper, and a helper that goes on after a usage limit.
- **The service restarts:** the state is saved, with the number of turns that still have to end, and the thread is still "Working", so it asks shed what happened meanwhile.
- **The timeline of a thread cannot be read for a moment:** what shed says is not taken then. The thread stands as before, and the service hears it again from shed. A stop that ends the turn stays asked then.
- **"Send now" on C:** while A runs, C joins it as a B. When A has ended and B is open, C goes first in the queue. The turn is not stopped in either case. An agent that takes no messages into a turn is stopped, and C goes next (#142).
- **The thread is on a cloud machine that has ended or is being ended:** C is refused as in state 2, waits again and the error is shown. It goes when the person has chosen where the thread goes on: on this computer or on a new machine. The new agent then gets the conversation told again (#167).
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
