//! A made-up Obsidian vault that looks like one in use: folders, daily
//! notes, properties, plugins' marks, and the odd things notes hold. The
//! tests read and change it; `cargo run -p katlendar-core --example
//! sample_vault -- <empty folder> [notes]` makes one to try the app on.

use std::fs;
use std::path::Path;

/// The tasks a vault read with the usual choices has: the note, its title.
pub const TASKS: &[(&str, &str)] = &[
    ("Daily notes/2026-12-21.md", "Call the plumber"),
    ("Daily notes/2026-12-22.md", "Return the library books"),
    ("Projects/Kitchen/Kitchen.md", "Empty the old cupboards"),
    ("Projects/Kitchen/Order the worktop.md", "Order the worktop"),
    ("Projects/Kitchen/Paint colours.md", "Paint colours"),
    ("Projects/Boat trip 2027.md", "Boat trip 2027"),
    ("Café & crème/Idées 💡.md", "Goûter chez Zoë 🍰"),
    ("Café & crème/Re\u{301}sume\u{301}.md", "Update the résumé"),
    ("Reference/Marks.md", "Every mark at once"),
    ("Reference/Marks.md", "Water the plants"),
    ("Reference/Marks.md", "Renew the passport"),
    ("Reference/Marks.md", "Half done"),
    ("Reference/Marks.md", "Called off"),
    ("Reference/Marks.md", "Already done"),
    ("Reference/Marks.md", "See [[Kitchen]] and ![[scan.png]]"),
    ("Reference/Marks.md", "The same line twice"),
    ("Reference/Marks.md", "The same line twice"),
    ("Reference/Syntax.md", "In a callout"),
    ("Reference/Syntax.md", "Numbered one"),
    ("Reference/Syntax.md", "With a star"),
    ("Reference/Syntax.md", "After the code"),
    ("Windows/Shopping.md", "Buy a kettle"),
    ("Windows/Shopping.md", "Buy tea"),
    ("Windows/With a mark.md", "Starts with a byte order mark"),
    ("Broken/Properties not closed.md", "Still read"),
    ("Broken/Properties not YAML.md", "Read as well"),
];

/// Words in the files that must never be read as a task.
#[allow(dead_code)]
pub const NOT_TASKS: &str = "NOT A TASK";

const NOTES: &[(&str, &str)] = &[
    ("Home.md", "---\naliases: [Start]\ncssclasses:\n  - wide\n---\n# Home\n\nToday: ![[2026-12-22]]\n\n- [[Kitchen]]\n- [[Boat trip 2027|The boat trip]]\n- [ ] NOT A TASK, it has no tag\n    - [ ] NOT A TASK either\n\n[Website](https://example.org/#task) and `#task` in code.\n"),
    ("Empty.md", ""),
    ("Only a line end.md", "\n"),
    ("Daily notes/2026-12-21.md", "# Monday\n\n## Log\n- 09:10 Coffee with [[Zoë]]\n- 11:00 Read 20 pages\n\n## To do\n- [x] NOT A TASK: water the plants\n- [ ] #task Call the plumber 📅 2027-01-04\n  - [ ] Find the number\n  - [ ] Ask about the boiler\n\t\n^log-21\n"),
    ("Daily notes/2026-12-22.md", "# Tuesday\n\n- [ ] Return the library books #task ⏫ ⏳ 2026-12-29 ^books\n- [ ] NOT A TASK\n\nSlept well.   \nTwo spaces above end a line.\n"),
    ("Daily notes/2026-12-23.md", "# Wednesday\n\nNothing to do."),
    ("Projects/Kitchen/Kitchen.md", "---\ntags: [project, home]\nstatus: active\nbudget: 4_000\n---\n\n# Kitchen\n\nThe plan is in [[Order the worktop]].\n\n- [ ] #task Empty the old cupboards 🛫 2027-01-02 📅 2027-01-09 🔼\n\t- [x] Buy boxes\n\t- [ ] Top row\n\t\t- [ ] Left\n\t\t\t- [ ] Glasses\n\t\t\t\t- [ ] Wine glasses\n\t\t\t\t\t- [ ] The six from grandma\n\t\t\t\t\t\t- [ ] Wrap each in paper\n\t\t- [ ] Right\n\tA line of text in between.\n\n\t- [ ] Bottom row\n- An ordinary item\n\t- [ ] NOT A TASK, under an ordinary item\n"),
    ("Projects/Kitchen/Order the worktop.md", "---\ntitle: Order the worktop\nstatus: in-progress\npriority: high\ndue: 2027-01-12\nscheduled: 2027-01-05\ntimeEstimate: 45\ntags:\n  - task\n  - kitchen\ncontexts: [home]\nprojects:\n  - \"[[Kitchen]]\"\ndateCreated: 2026-12-20T10:15:00.000+01:00\ndateModified: 2026-12-22T18:02:11.000+01:00\ntimeEntries:\n  - startTime: 2026-12-22T17:30:00.000Z\n    endTime: 2026-12-22T17:55:00.000Z\n    description: Measuring  # twice\n---\n\nOak or stone?\n\n- [x] Measure\n- [ ] Compare three offers\n  - [ ] The one in town\n    - [ ] Ask for a sample\n- [ ] Pay the deposit\n\n| Shop | Price |\n| ---- | ----: |\n| Town | 420 |\n"),
    ("Projects/Kitchen/Paint colours.md", "Pick a colour for the wall. #task\n\n- [ ] Buy samples\n- [ ] Try them by daylight\n"),
    ("Projects/Boat trip 2027.md", "---\ntags: task\nstatus: open\ndue: \"2027-06-01\"\ncompletedDate:\n---\n1. [ ] Ask who comes\n2. [ ] Rent the boat\n\n> [!note] Weather\n> Best in June.\n"),
    ("Café & crème/Idées 💡.md", "## Fête\n\n* [ ] #task Goûter chez Zoë 🍰 [due:: 2027-02-14] [priority:: low]\n    * [ ] Un gâteau\n        * [ ] Des œufs 🥚\n"),
    ("Café & crème/Re\u{301}sume\u{301}.md", "- [ ] #task Update the résumé #work/apply 📅 2027-01-20\n"),
    ("Reference/Marks.md", "- [ ] #task Every mark at once #home 🆔 ab12 ⛔ cd34 🔺 ➕ 2026-12-01 🛫 2027-01-03 ⏳ 2027-01-04 📅 2027-01-05 ^every\n- [ ] #task Water the plants 🔁 every 3 days 📅 2026-12-28\n- [ ] #task Renew the passport 🔁 every year on the 1st of March 📅 2027-03-01\n- [/] #task Half done\n- [-] #task Called off ❌ 2026-12-10\n- [x] #task Already done 📅 2026-12-12 ✅ 2026-12-11\n- [ ] #task See [[Kitchen]] and ![[scan.png]]\n- [ ] #task The same line twice\n- [ ] #task The same line twice\n- [ ] #tasks NOT A TASK, another tag\n"),
    ("Reference/Syntax.md", "```md\n- [ ] #task NOT A TASK, in code\n```\n\n~~~\n- [ ] #task NOT A TASK, in code too\n~~~\n\n%%\n- [ ] #task NOT A TASK, in a comment\n%%\n\n> [!todo] A callout\n> - [ ] #task In a callout 📅 2027-01-30\n>     - [ ] With one below\n\n| Box | NOT A TASK |\n| --- | --- |\n| - [ ] | `#task` |\n\n1. [ ] #task Numbered one\n* [ ] #task With a star\n- [] NOT A TASK, no box\n- [ ]#task NOT A TASK, no space\n\n$$\nx = y\n$$\n\n- [ ] #task After the code\n  ```sh\n  echo \"- [ ] #task NOT A TASK, code in a task\"\n  ```\n  - [ ] A step after code\n\nText[^1]\n\n[^1]: A footnote.\n"),
    ("Windows/Shopping.md", "# Shopping\r\n\r\n- [ ] #task Buy a kettle 📅 2027-01-08\r\n  - [ ] Compare prices\r\n- [ ] #task Buy tea"),
    ("Windows/With a mark.md", "\u{feff}- [ ] #task Starts with a byte order mark\n- [ ] milk\n"),
    ("Broken/Properties not closed.md", "---\ntitle: Never closed\ntags: [task\n\n- [ ] #task Still read\n"),
    ("Broken/Properties not YAML.md", "---\ntitle: \"one\n  : : {\n\t- tab\n---\n- [ ] #task Read as well\n"),
    (".obsidian/app.json", "{\n  \"alwaysUpdateLinks\": true\n}"),
    (".obsidian/notes.md", "- [ ] #task NOT A TASK, a settings folder\n"),
    (".trash/Old.md", "- [ ] #task NOT A TASK, thrown away\n"),
    ("Projects/.hidden/Note.md", "- [ ] #task NOT A TASK, hidden\n"),
    ("Attachments/list.txt", "- [ ] #task NOT A TASK, not a note\n"),
    ("Attachments/Plan.canvas", "{\"nodes\":[{\"id\":\"a\",\"type\":\"text\",\"text\":\"- [ ] #task NOT A TASK\"}],\"edges\":[]}"),
    ("Home.sync-conflict-20261222-101500-ABCDEFG.md", "- [ ] #task NOT A TASK, a sync program's copy\n"),
];

/// Makes the vault in the folder `dir`, with `more` plain notes beside the
/// ones above, one in ten of them with a task. `outside` is a folder the
/// vault has links to, to be left alone; None where links can't be made.
pub fn make(dir: &Path, outside: Option<&Path>, more: usize) {
    let put = |name: &str, bytes: &[u8]| {
        let p = dir.join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    };
    for (name, text) in NOTES {
        put(name, text.as_bytes());
    }
    put(
        "Attachments/scan.png",
        b"\x89PNG\r\n\x1a\n- [ ] #task NOT A TASK\n",
    );
    // not UTF-8: read by nobody, so changed by nobody
    put("Broken/Latin 1.md", b"- [ ] #task NOT A TASK, caf\xe9\n");
    for i in 0..more {
        let mut text = format!("---\ntags: [archive]\n---\n# Note {i}\n\nWritten on day {i}, see [[Home]].\n\n- [ ] a loose box\n");
        if i % 10 == 0 {
            text += &format!("- [ ] #task Archive job {i} 📅 2027-03-01\n    - [ ] a step\n");
        }
        put(
            &format!("Archive/{}/{}/Note {i}.md", 2000 + i % 25, 1 + i % 12),
            text.as_bytes(),
        );
    }
    #[cfg(unix)]
    if let Some(out) = outside {
        fs::create_dir_all(out).unwrap();
        fs::write(out.join("Private.md"), "- [ ] #task NOT A TASK, outside\n").unwrap();
        std::os::unix::fs::symlink(out, dir.join("Shared")).unwrap();
        std::os::unix::fs::symlink(out.join("Private.md"), dir.join("Linked.md")).unwrap();
    }
    #[cfg(not(unix))]
    let _ = outside;
}
