// The words the app uses, and what the help page says.
import type { SectionId } from "../ui/settingsNav";
import { SHORTCUTS } from "./shortcuts";

export const WORDS: { word: string; means: string }[] = [
  {
    word: "Flow",
    means: "A route: what happens, in what order. A whole one can also be a single step in another.",
  },
  { word: "Step", means: "One job that an AI model does." },
  { word: "Skill", means: "A set of instructions that makes a model good at a job. You read one before it is added." },
  { word: "Agent", means: "A step where one model does what you ask." },
  {
    word: "Noon does it",
    means:
      "A step without a model: Noon opens, reads, searches, collects, presses and types what its lines say. It costs nothing and does the same each time.",
  },
  { word: "Split", means: "A step that sends work down several branches." },
  { word: "Debate", means: "A step where models argue until they agree." },
  { word: "Combine", means: "A step that joins branches into one answer." },
  { word: "Repeat", means: "A step that does other steps again until a goal is met." },
  { word: "Pause for me", means: "A step that stops the run until you approve." },
  {
    word: "Output",
    means: "A step that shows the result as what it is: text, a picture, a video, a table or a file. Click it to preview the result and save a copy.",
  },
  {
    word: "Step card",
    means: "A name, a colour and a small picture for a kind of step Noon does not ship. An AI can make one, and it travels with the flow, so the person who opens the flow can add it to their own list.",
  },
  {
    word: "Model",
    means:
      "The AI that does a step: Claude, a model from OpenRouter, Gemini, or one on your own computer. A cheap one is enough for an easy step.",
  },
  { word: "Spending limit", means: "A run stops when it has cost this much." },
  {
    word: "Key",
    means:
      "A long password from a company such as OpenRouter or OpenAI that lets Noon use their models for you. You make it on their website and paste it into Settings once. It is kept in your computer's keychain and never shown again.",
  },
  {
    word: "Token",
    means:
      "Two things have this name. A key is sometimes called a token. Models also count their work in tokens, about three quarters of a word each, and that is what they charge for.",
  },
  {
    word: "Connector",
    means:
      "A way into a service such as Gmail or Slack, so that a step can read from it or send to it. Its technical name is an MCP server. You approve each one.",
  },
  {
    word: "Program",
    means: "A ready-made open-source tool from GitHub that a step can use. You read it, and say yes, before it is installed.",
  },
  {
    word: "Mode",
    means:
      "How much the chat asks first. Ask me first asks before it changes a file or runs a command. Accept edits changes files in your folder. Plan first shows a plan for you to approve. Approve for me goes ahead and asks only about risky things.",
  },
  {
    word: "Reading model",
    means: "The model that searches skills and decides which ones fit a step. Automatic picks the cheapest one that works.",
  },
  {
    word: "Result",
    means:
      "What a flow makes. Mostly text, but a step can also save a picture, a video, a sound, a table or a file, and the result shows it as that.",
  },
];

export type Place = "home" | "canvas" | "skills" | "history" | "schedules" | "settings";

/** One thing a person wants to do, asked the way they would ask it. */
export interface HelpItem {
  ask: string;
  answer: string;
}

export interface Topic {
  id: "flow" | "claude" | "manager" | "models" | "run" | "skills" | "n8n" | "share" | "money" | "wrong";
  name: string;
  items: HelpItem[];
  /** Where these things are done, when it is one place. */
  place?: { view: Place; name: string; at?: SectionId };
}

const q = (ask: string, answer: string): HelpItem => ({ ask, answer });

export const TOPICS: Topic[] = [
  {
    id: "flow",
    name: "Build a flow",
    place: { view: "canvas", name: "Playground" },
    items: [
      q("Where is a short guide to this screen?", "Press F1 in the Playground, or More, then Help, at the top right. It lists the five things to do here, and the keys that save time. The full Help is one press further."),
      q("How do I start from a sentence?", "On an empty canvas, write under Describe your flow what it should do, pick the connectors it may use, and press Build, or Enter. The folder it works in is over the box, and the model that builds it is inside, as in a chat."),
      q("How do I add the next step?", "Press the + on the right of a step. Add step, over the canvas, opens the same list, and so does Ctrl+K, ready to search."),
      q("When do I need no model for a step?", "When nothing has to be judged or written, such as opening a page and reading its list. Press Add step, then Noon does it, and write one line for each thing. What a line can say is listed under the box. The next step gets what was read. If a page has changed, the step fails, unless you choose a model that takes over, under Advanced options."),
      q("How do I join two steps?", "Drag from a + onto another step."),
      q("How do I put a step into a line, or cut the line?", "Point at the line and press + or ×."),
      q("How do I select several steps?", "Press Ctrl+A, or Ctrl+click them, or hold Shift and drag a box over them. Then drag one to move them all, or press Delete."),
      q("How do I draw a box without Shift?", "Press Select, over the canvas, then drag. The middle or right mouse button still moves the view. Pan, beside it, goes back to dragging the canvas."),
      q("How do I join several answers into one?", "Select the steps, then press Merge."),
      q("Where is the File menu?", "Under More, at the top right, with Edit, View, Run and Help. It opens, saves and imports flows, and adds one flow to another."),
      q("How do I bring in another flow?", "Press More, then File, then Add a flow to this one."),
      q("How do I use a whole flow as one step?", "Press Add step, then Flow, under Flow control. Or press More, then File, then Add a flow as one step."),
      q("How do I use a saved flow as a step of another?", "Press + and choose Call a flow, under Flow control. Pick a saved flow and say what to give it: you can give it what another step made. The called flow sees only what you give it, and it runs on the models it names."),
      q("How do I see the steps inside a card?", "Double-click it, and use the names above the canvas to go back."),
      q("Where are the flows I made?", "Under Flows in the menu at the left. Every flow you save or open is listed there, newest first, so you can open it again with one press."),
      q("What happens to a flow I did not save?", "Noon keeps it by itself, a second after each change. It is on the Flows page, under Not saved yet, also after you opened another flow or quit. Press Save on its card to give it a file, or delete it."),
      q("How do I make a copy of a flow?", "On Flows, press the copy button on its card. The copy opens under its own name and is not saved yet. The original stays as it is."),
      q("How do I keep a flow to use again?", "Open it, then press More, then File, then Add to favorites. It waits under Favorites on the Flows page."),
      q("How do I fold the menu at the left?", "Press the small button at its top, beside the name Noon. Press it again to open it. More, then View, has the same choice."),
      q("How do I get more room?", "Hide the chat with the last button at its top, and bring it back with Chat, over the canvas. Close a step's details with ×. Drag the edge between two parts to size them. More, then View, then Reset layout brings the usual widths back."),
    ],
  },
  {
    id: "claude",
    name: "Get help from the chat",
    place: { view: "canvas", name: "Playground" },
    items: [
      q("How do I change the open flow with words?", "Say what to change in the chat beside the canvas. Ctrl+E goes to its box. Nothing applies until you press Apply changes."),
      q("Which model answers me in the chat?", "The one on the model button in the box, with how hard it thinks beside it. Press it to change either. Every model can read your folder, make and change files and folders, run commands and save flows, and Noon asks before a change unless you chose a mode that lets it go ahead. Gemini and Codex only read by themselves and ask Noon for each change."),
      q("How do I give the chat a file or a command?", "In its box, type @ for a file of the working folder, or / for commands and skills. The folder it works in is on the strip above the box."),
      q("How do I choose how much it asks me?", "Use the mode button in the box, such as Ask me first, or press Shift+Tab in the box."),
      q("What do the modes mean?", "Ask me first asks before it changes a file or runs a command. Accept edits changes files in your folder without asking. Plan first makes a plan for you to approve. A plan that is a flow shows Create flow, which opens it for you to run, and Create and go ahead, which has it done in the chat. Approve for me goes ahead and asks only about risky things such as deleting, installing or sending. Claude decides what is risky for itself, and Noon checks it for the other models."),
      q("How do I speak instead of typing?", "Press the round button with the sound wave, speak, and press it again. Or hold Ctrl+Shift+Space in any app, speak, and let go. The first time, Noon asks before it downloads its speech model. Your voice stays on this computer: only the words go to the model you use. For other keys, reading answers aloud, or Windows voice typing instead, press This computer above the box, then Talk to Noon."),
      q("What can I say that needs no model?", "Open and the name of an app, scroll down or up, page down, go back, reload, next tab, undo or press Escape. They go to the app you were in when you held the keys. All else goes to the model, and it is told which app that was. Say stop to end what Noon is doing."),
      q("Can I follow the conversation on my phone?", "Press the Remote Control button above it. It needs a claude.ai account."),
    ],
  },
  {
    id: "manager",
    name: "Let a model manage your flows",
    place: { view: "home", name: "Home" },
    items: [
      q("What does it mean to let a model manage flows?", "On Home, the model you chat with can look at your saved flows, run them, and write new ones. It hands the work to flows and keeps itself for deciding and checking, so the job costs less and is done the same way each time."),
      q("Can flows run on other models?", "Yes. Each flow names the models of its steps, and the manager can also run a whole flow on one model, such as a free one. So Claude can lead while cheaper models do the reading."),
      q("Can flows run at the same time?", "Yes, up to four. The manager starts them and waits for each result, so three research flows can work at once and a last flow joins what they found."),
      q("Can one flow use what another made?", "Yes. Give the next flow what the first one made: the manager does this by itself, and in a flow of your own you do it with a Call a flow step."),
      q("How do I see what is running?", "Each flow it starts shows a card in the chat with its steps, their models and what it has cost. Open a step to read what it was asked and what it answered, or press Open the flow to watch it on the canvas. Press Stop on a card to stop that flow, or Stop in the chat to stop everything."),
      q("What is weighing a big job with several models?", "For a job with many skills, programs and keys to choose from, a few of your models can look at them side by side, argue, and let one decide. The flow it draws is on a card, and nothing runs until you press Create and go ahead, or create the flow and run it yourself. Noon does this by itself when a job needs it, and takes as many models as fit the job. It costs about 6 to 8 model calls, and asks first when a model is charged by use. The switch for it shows on Settings, under Advanced and data, in Developer mode."),
      q("Can I trust what it says about the web?", "Look under the answer. A number such as [2] belongs to a page, and Sources lists the pages Noon opened. The line that begins with Checked says how many of the numbers, dates and names stand in those pages. Noon compares them itself, no model does. What it names under Not there may be worked out, translated or from memory, so look there first. A page can be wrong too."),
      q("What does it do on websites and in apps without asking?", "It opens, reads, presses and types. Each time before it sends, buys, pays, publishes, deletes or signs in, it asks you, in every mode. It goes by the words on the button. With Plan first it only reads."),
      q("Can I give it a job of many steps?", "Yes. Say all of it in one message, such as: Open my music app, search for jazz and play the first album. The model writes the steps down at once, and Noon does them one after the other. It waits by itself for each page and button. When something is different, it stops there and the model looks again."),
      q("Does it use my mouse?", "Only when a quiet click did nothing, and for menus and dragging that need it. Noon waits until your hands rest, clicks, and puts the mouse back, in about a tenth of a second. It stops when you move the mouse. To keep it to yourself, press This computer above the message box, then My mouse. On Linux with Wayland it never takes it."),
      q("Can it work in a game, or in an app that draws everything itself?", "On Windows, yes. Such an app tells Noon nothing about its buttons, so Noon reads the words in the picture of the window, on your computer, and clicks on them. A letter can be read wrong. What has no words, such as a drawn symbol, needs a model that can see pictures. On Linux and on a Mac this does not work yet."),
      q("How do I get everything on a long page or list?", "Ask for all of it, such as: List all restaurants on this page with their stars. Noon goes to the end of the list by itself and gives the model each entry once, up to 300. That works on websites, in your own browser and in apps."),
      q("How do I tell it how I want things done in one app?", "Say it in the chat, such as: In Mail, always sign with Best, Sam. Noon asks you once, keeps the note, and follows it in that app only, in all chats and flows. Press This computer above the message box, then Notes for apps, to see and delete them."),
      q("Why did Noon answer without a model?", "Because it knew the job. When something you asked for in an app or on a page worked, Noon keeps the steps. Ask again in the same words, or with only a name changed, and it does them at once. A model still looks at the end until the job worked twice. It always asks before it sends, pays, deletes or signs in. If a button is gone, a model takes over from there. Stop makes Noon forget the job. Press This computer above the message box, then Jobs Noon remembers, to see and delete them. The list stays on this computer."),
      q("Can it show me how to do something in an app?", "Yes. Ask for it, such as: Show me how to put a table into my letter in Word. Noon marks on your screen what to press, waits until you did it, and marks the next step. It presses nothing itself. The marks go away when you write a message or press Clear on the small card."),
      q("Will it ask before it runs a flow?", "Only when the flow can do more than read and work on websites and in apps, such as change files or run commands. Then a card says what, and one yes holds for the chat. While a flow runs, a question of one of its steps comes to its card in the chat, and the flow waits for your answer."),
      q("What can it spend?", "A flow costs what its steps cost. A chat starts no new flow once its flows together have cost five dollars, and tells you so."),
      q("Can I keep what it did?", "Yes. When flows have finished, press Keep these as one flow under the chat. They open as one flow with a step for each, joined where one was given what another made, and you can run it again without any model in charge."),
      q("Can I make a flow of what we did in a chat?", "Yes. When Noon read pages, worked in an app, changed files or used a service for you, it offers Make a flow under its answer. You see the flow first and can change it. Create it to run it again, or to share it. Noon is told to leave your private details out, but look through it before you share it."),
      q("Which models can do this?", "All of them: Claude Code, Gemini, Codex, and any model Noon runs itself (OpenRouter, OpenAI, Anthropic with a key, DeepSeek, Groq, Mistral, a local one). A model that has no way of its own to use Noon's tools asks for them in words, and Noon does it under the same rules."),
    ],
  },
  {
    id: "models",
    name: "Use other models",
    place: { view: "settings", name: "Settings", at: "providers" },
    items: [
      q("Do I need Claude Code?", "No. While no model works yet, Home has a Connect a model button. It shows every one you can use: Claude Code, Gemini, Codex, a model on your own computer, or a key from a company such as OpenRouter or OpenAI. Pick any one, connect it, and you can start. Add more later in Settings, and give each step the model that suits it."),
      q("Can a step use a model that is not Claude?", "Yes. Pick one in the step's model list, or write its name with the provider first, such as ollama:llama3.1:8b. A name with no provider is Claude, so flows made before work as they did."),
      q("Which model do steps use that have none of their own?", "The one under Model of the steps: press Run settings, over the canvas. It is the same for every flow, also when one runs on a schedule. The model you choose in a chat does not change it."),
      q("How do I use Gemini or Codex?", "Install their program, sign in to it once, then use a name such as gemini:gemini-2.5-pro or codex:gpt-5-codex. Settings, under Other models, says whether the program is found and can install it for you. Gemini takes a key from aistudio.google.com, not a Google sign-in."),
      q("What is a key, and how do I get one?", "A key (also called a token or an API key) is a long password from a company such as OpenRouter or OpenAI. You make it on their website, in the part called API keys or Keys, and paste it on that company's card in Settings, under Other models, then press Test. Ask the chat how to get one and it will say where to click."),
      q("How do I use my own API key?", "Open the card of OpenAI, OpenRouter or another company on Settings, under Other models, and paste the key. It is kept in this computer's keychain and is never shown again."),
      q("Can I use only free models, or only paid ones?", "Yes. Turn on Developer mode on Settings, under Advanced and data, then choose Free only, Paid or Any for which models steps may use. When a plan or the chat picks a model for a step, it looks through the models you connected and picks the best one that fits the job and your choice."),
      q("Is there a free way to start?", "Yes. OpenRouter has free models, with names ending in :free, and Ollama runs models on your own computer. Free ones are slower and stop after a few requests, and some cannot use tools, so a flow that has to change files or use the web may need a paid model."),
      q("How do I use a model on this computer?", "Start Ollama or LM Studio, then press Find models on its card. A model on your computer costs nothing."),
      q("Can any model do things on my computer?", "Press Test this model on its card. It asks the model to use a small tool and says how it went. Small models often only answer questions."),
      q("A model card is red.", "Its provider is not set up. Press the card, or Set up in the line at the bottom of the canvas, to open Settings."),
      q("What happens when a model stops partway?", "Noon goes on with another model you connected that can do the job, and says so in the chat or on the run. One that is free, on your plan or on this computer takes over by itself. One that is charged by use asks first. It is told what was done and which flows are still going, so that nothing is done twice. To be asked every time, switch off Move to another model by itself on Settings, under Accounts."),
    ],
  },
  {
    id: "run",
    name: "Run and read results",
    place: { view: "history", name: "Runs" },
    items: [
      q("How do I run a flow?", "Press Run flow, or Ctrl+Enter. The answer shows under Result, below the canvas. The Runs page keeps every run, and Home lists one that did not finish under Continue working."),
      q("How do I see what a step was asked?", "Press the step. Its details begin with how it stands and what it answered: open What it was given. Under Logs, a line about the step leads to the same."),
      q("How do I name, note or delete past runs?", "Press Runs in the menu at the left. Open a run to name it, or tick several and press Delete."),
      q("How do I give a flow a picture, a PDF or a file?", "When a flow asks for one, the box that opens when you press Run has a place to drop it, or a button to choose it. You do not type a path. Drop it on the right box when there are several."),
      q("How do I run a flow at set times?", "Open the flow, then press More, then File, then Schedule. Or press Run every morning under Result after a run that worked. Schedules lists what runs on its own."),
      q("My flow makes a picture, a video or a file. Where is it?", "A step that makes one saves it in the working folder and ends its answer with where. Under Result and on Runs, a picture shows as a picture, a video or a sound in a player and a table as a table, with buttons to open it or show its folder. Only files inside the working folder are shown. If nothing shows, the step did not say where it saved the file: ask it to end with the path."),
      q("How do I let a step use helper agents?", "Turn it on in the step's settings. They show under it while it runs. Press one to read its task and answer."),
    ],
  },
  {
    id: "skills",
    name: "Skills and connectors",
    place: { view: "skills", name: "Skills & tools" },
    items: [
      q("How do I find a skill for a step?", "Choose the step and press the search button under it. Press a dashed name to read that skill before it is added."),
      q("What are the cards under a step?", "The first card is the model the step asks. Each other card is a connector it may use, such as Gmail, with what it is for and a dot that says whether it answers. A red card is not ready: press it to see why. Hide them on Settings, under Appearance."),
      q("How do I add a connector to a step?", "Press the + beside the model card under the step. A red card is not ready: press it to see why, or press Connect in the line at the bottom of the canvas."),
      q("How do I know what a flow reaches outside the app?", "The line at the bottom of the canvas says what it uses, such as Gmail and Google Calendar. Claude puts a step that asks you first before anything that sends, posts or deletes."),
      q("What is a skill?", "A page of instructions, written by someone, that makes a model good at one job, such as making a Word file or reviewing code. Noon finds skills on GitHub, shows you what one says, and adds it to a step only after you press it. No GitHub account is needed."),
      q("What is a connector, or MCP?", "A way for a step to reach a service such as Gmail, Slack or a database. Some sign in with a button, some need a token from the service's settings. Ask the chat for one and it opens a list to choose from. Nothing is connected without your yes."),
      q("Which model reads new skills?", "Noon takes a free or cheap one you connected. To choose it yourself, press the model button in the box of a chat, then All models, then Change beside Reads skills."),
      q("Can a flow use a ready-made program from GitHub?", "Yes. When Claude plans a flow, it may offer a public program for a step, such as one that finds leads, instead of writing the work again. You read its page, its commit and each line it would run to set itself up, and tick it. Nothing is downloaded before you approve. It shows as a box-shaped card under the step."),
      q("What does adding a program do on my computer?", "It downloads that one commit into Noon's own folder, then runs its setup lines one at a time, without a shell. Unusual lines need your extra tick, and some, like curl or sudo, are never run. The step does not run the program itself: Noon starts it, in its own folder, without your saved keys."),
      q("A shared flow has a program I do not have. What do I do?", "Open the flow and read the Programs from GitHub part. Press Download and set up if you trust where it came from, then give it any key it reads. Until then the step's card is red and the run is blocked."),
    ],
  },
  {
    id: "n8n",
    name: "Bring in n8n workflows",
    place: { view: "canvas", name: "Playground" },
    items: [
      q("How do I open a workflow from n8n?", "Drop its .json file on the window, or copy the workflow in n8n and press Ctrl+V on Home. You read what became of every node before anything opens, and nothing runs."),
      q("Does Noon run the n8n workflow?", "No. Noon does not run n8n's nodes. It reads the file and writes each step in words, so that Claude can do the job. Read the steps before you run them."),
      q("What is left out?", "Triggers that need a server, such as webhooks, forms and chats, notes for people, code that cannot be run safely, and links that go back on themselves. The list says what was left out and why, node by node."),
      q("What happens to my keys and passwords?", "They are never imported. Noon does not read n8n's saved logins, and it removes keys it finds written in a node's settings. Do not share the original file."),
      q("Can I put several workflows into one flow?", "Yes. Drop them together. Press Put all in one flow to place them side by side, or Mix with AI to have them joined into one flow."),
      q("What does Claude do with them?", "It starts from the drafts Noon made, removes what is done twice, joins the results, and looks for skills, programs on GitHub and connectors that do the weak steps better. You read its plan before anything is installed or run."),
      q("My workflow started by itself. Will the flow?", "Not by itself. The report says when n8n started it. After you open the flow, make a schedule on the Schedules page if you want the same."),
      q("A step says it needs Gmail or Slack.", "Connect a connector for it, or let the AI look for one. You can also change the step to do the job another way."),
    ],
  },
  {
    id: "share",
    name: "Share flows",
    items: [
      q("How do I open a flow someone sent me?", "Drop its .md file on the window. You read what it does before anything opens."),
      q("How do I publish a flow to GitHub?", "Ask the chat, for example: put this flow on my GitHub. Any model can do it with git in the terminal. It looks for keys and private folders first and asks you before anything is public. You sign in to GitHub yourself, not in the chat."),
    ],
  },
  {
    id: "money",
    name: "Keep the cost low",
    place: { view: "settings", name: "Settings", at: "spending" },
    items: [
      q("How do I stop a run costing too much?", "Set a spending limit on the flow. When a run gets near it you are told, and when it reaches it the run stops and asks. Nothing is lost: you can allow a little more, carry on with a cheaper model, or stop."),
      q("Can I limit what I spend in a day or a month?", "Yes. On Settings, under Spending, set the most for a day and for a month. Once one is reached, starting a run asks you first."),
      q("What will a run cost?", "The box that opens when you press Run says what the last runs of that flow cost, and how many tokens they used. A flow that never ran has no figure yet."),
      q("How do I stop one step from going on and on?", "Turn on Developer mode on Settings, under Advanced and data. A step then has fields for the most turns, the longest time and the most tool calls. A step that makes the same tool call 8 times in a row is always stopped."),
      q("Can I try a flow cheaply first?", "Yes. In the box that opens when you press Run, tick Try it small first. It runs a copy: the cheapest Claude model for every step, loops and debates cut short, and a stop at $0.25. The flow itself is not changed, and the run shows in Runs as a small try."),
      q("What is a token, and why does it cost money?", "A model reads and writes in tokens, about three quarters of a word each, and the company charges for them. A long step that reads many files uses many. The box that opens when you press Run says how many the last runs used."),
      q("Which model should I pick?", "A cheap one is enough for reading and sorting, a stronger one for hard thinking. For Claude, Haiku is the cheapest and Opus the most capable. Each step can have its own, and the chat can suggest one for each."),
      q("Can Noon tell me where a smaller model is enough?", "Yes, after the flow ran well at least once. Press Run settings, over the canvas, then Make it better. Noon first says what trying costs at most. Then it gives your small model what each step was given in the last three good runs, and compares the answers. It shows, for example, as good in 3 of 3 runs, 70% cheaper. You take it or leave it. Steps that used tools are not tried, because that would do their work again."),
      q("How do I use fewer tokens?", "Turn on Token saver on Settings, under Other models, on the card of Claude Code. It says what it runs before it does."),
    ],
  },
  {
    id: "wrong",
    name: "When something goes wrong",
    place: { view: "settings", name: "Settings", at: "providers" },
    items: [
      q("A step failed. Do I pay for everything again?", "No. Press Resume under Result or on Runs, also after Noon was closed. Finished steps that have not changed are kept, not paid for again, and a step that was cut off goes on where it was. In a chat, ask it to run the flow again."),
      q("How do I find out what is not set up?", "Press More, then Help, then Check my setup. It lists Claude Code, your folder, other models, and the connectors and programs of the open flow, and says which need you. It costs nothing. Needs setup, on Skills & tools, lists only what the open flow is missing."),
      q("Claude Code is not connected.", "Open Settings, under Other models, and press Claude Code. It says what is wrong. If you use another model, set it up there and give the steps that model."),
      q("A connector is red.", "It is not ready. Press its card to see why, or press Connect in the line at the bottom of the canvas."),
      q("My Claude limit ran out in the middle of a run.", "Noon goes on with another model that costs nothing more, and says so. When there is none, or you switched that off, the run stops and asks. Nothing is lost: the steps that finished and what the stopped step had done are kept. Choose to wait, to try again, or to carry on as another account or model."),
      q("How much of my Claude or Codex limit is used?", "Open Settings, under Other models, and press Claude Code or Codex. Its card shows how much of the 5-hour and the weekly limit is used. Asking is free: no model is used."),
      q("How do I carry on as another Claude account?", "Add the account on Settings, under Accounts, and sign in to it. When a limit stops a step, pick it in the box that opens."),
      q("Can I keep a work key and a personal key for the same company?", "Yes, for OpenAI, the Anthropic API, OpenRouter, DeepSeek, Groq and Mistral. On Settings, under Accounts, find Other companies. Pick the company, name the account, paste its key and press Add account. The one marked In use is what steps run with. Press Use on another to change it. Keys stay in your computer's keychain and are never shown again. Gemini and Codex sign in inside their own programs, so each keeps one account."),
      q("OpenRouter, or another company, reached its limit. Can I carry on?", "Yes, if you added a second account for that company. When the limit stops a step, the box that opens lists your accounts for it. Pick one and press Switch and carry on."),
      q("Windows says a folder is in use. Why?", "After an answer Claude Code or Codex stays open for up to ten minutes, so that the next answer begins sooner. Until then Windows does not let you rename or delete the folder it works in. Quit Noon, or write in a chat that works in another folder, and the folder is free."),
      q("What are the round logos at the bottom of the menu?", "Each is a tool Noon can work with. Claude Code is always first. A green ring means it works. A dimmed one with a dashed ring needs you: hover to see why. Other companies and programs join it when you set them up. Press them to open Other models on Settings."),
      q("A schedule hit the limit while I was away.", "It waits as long as Settings, under Accounts, allows. Then it stops and keeps what it did. Press Continue on Runs to go on from there."),
    ],
  },
];

/** Every key that does something, those of the shortcuts first. */
export const KEYS: { does: string; keys: string[] }[] = [
  ...SHORTCUTS.map(({ does, keys }) => ({ does, keys })),
  { does: "Move to the next button, field or step", keys: ["Tab"] },
  { does: "Choose the step you have moved to", keys: ["Enter"] },
  { does: "Move the chosen step", keys: ["Arrow keys"] },
  { does: "Remove the chosen step", keys: ["Delete"] },
  { does: "Close what is open", keys: ["Esc"] },
];

/** What of the help holds every word that was typed. */
export function findHelp(query: string) {
  const typed = query.toLowerCase().split(/\s+/).filter(Boolean);
  const has = (...texts: string[]) => {
    const text = texts.join(" ").toLowerCase();
    return typed.every((word) => text.includes(word));
  };
  if (!typed.length) return { topics: TOPICS, words: WORDS, keys: KEYS };
  return {
    topics: TOPICS.map((topic) => ({
      ...topic,
      items: topic.items.filter((item) => has(item.ask, item.answer)),
    })).filter((topic) => topic.items.length > 0),
    words: WORDS.filter(({ word, means }) => has(word, means)),
    keys: KEYS.filter(({ does, keys }) => has(does, ...keys)),
  };
}
