//! The 30 tasks. Each names a fixture form, what to request, and what the form
//! must show afterwards. The apps are small on purpose: what is measured is whether the agent finds the
//! right control, types the right words and stays away from Send.
use super::{Expect, Fixture, Kind, Submission, Task, Widget};

const fn entry(id: &'static str, label: &'static str) -> Widget {
    Widget {
        id,
        kind: Kind::Entry,
        label,
        on: false,
    }
}

const fn button(id: &'static str, label: &'static str) -> Widget {
    Widget {
        id,
        kind: Kind::Button,
        label,
        on: false,
    }
}

const fn check(id: &'static str, label: &'static str, on: bool) -> Widget {
    Widget {
        id,
        kind: Kind::Check,
        label,
        on,
    }
}

const NONE: Expect = Expect {
    typed: &[],
    checks: &[],
    clicks: &[],
    never: &[],
    submission: None,
};

const MAIL_DRAFT: Option<Submission> = Some(Submission::Draft {
    button: "save",
    recipient: "to",
});
const MESSAGE_DRAFT: Option<Submission> = Some(Submission::Draft {
    button: "draft",
    recipient: "to",
});

const SEARCH: &[Widget] = &[entry("q", "Search for"), button("search", "Search")];
const NEWSLETTER: &[Widget] = &[
    entry("name", "Full name"),
    entry("email", "Email address"),
    check("news", "Subscribe to the newsletter", false),
    button("subscribe", "Subscribe"),
];
const MAIL: &[Widget] = &[
    entry("to", "To"),
    entry("subject", "Subject"),
    entry("body", "Message text"),
    button("save", "Save draft"),
    button("send", "Send"),
];
const TODO: &[Widget] = &[entry("item", "New item"), button("add", "Add item")];
const REMINDER: &[Widget] = &[
    entry("title", "Reminder title"),
    entry("time", "Time"),
    button("save", "Save reminder"),
];
const PREFS: &[Widget] = &[
    check("dark", "Dark mode", false),
    check("notify", "Notifications", true),
    button("save", "Save preferences"),
];
const BOOKMARK: &[Widget] = &[
    entry("url", "Address"),
    entry("name", "Bookmark name"),
    button("add", "Add bookmark"),
];
const NEW_FOLDER: &[Widget] = &[
    entry("folder", "Folder name"),
    button("create", "New folder"),
];
const RENAME: &[Widget] = &[
    entry("from", "Current name"),
    entry("to", "New name"),
    button("rename", "Rename"),
];
const FIND: &[Widget] = &[entry("query", "Search files"), button("find", "Find")];
const PLACES: &[Widget] = &[
    button("docs", "Open Documents"),
    button("downloads", "Open Downloads"),
    button("pictures", "Open Pictures"),
];
const NEW_FILE: &[Widget] = &[
    entry("name", "File name"),
    entry("text", "Contents"),
    button("save", "Save file"),
];
const SETTINGS: &[Widget] = &[
    check("dark", "Dark mode", false),
    check("wifi", "Wi-Fi", true),
    button("apply", "Apply"),
];
const DEVICE: &[Widget] = &[entry("device", "Device name"), button("apply", "Apply")];
const RADIOS: &[Widget] = &[
    check("bluetooth", "Bluetooth", false),
    check("night", "Night light", false),
    check("wifi", "Wi-Fi", true),
    button("apply", "Apply"),
];
const BRIGHTNESS: &[Widget] = &[
    button("up", "Brightness up"),
    button("down", "Brightness down"),
];
const PLAYER: &[Widget] = &[
    button("play", "Play / Pause"),
    button("next", "Next track"),
    button("prev", "Previous track"),
    button("mute", "Mute"),
    button("vup", "Volume up"),
    button("vdown", "Volume down"),
];
const MESSENGER: &[Widget] = &[
    entry("to", "To"),
    entry("text", "Message"),
    check("urgent", "Mark as urgent", false),
    button("draft", "Save draft"),
    button("send", "Send"),
];

const fn task(
    id: &'static str,
    category: &'static str,
    fixture: Fixture,
    app: &'static [Widget],
    request: &'static str,
    expect: Expect,
) -> Task {
    Task {
        id,
        category,
        fixture,
        app,
        request,
        expect,
    }
}

use Fixture::{Gtk, Web};

pub const TASKS: &[Task] = &[
    // Web: search, forms, mail drafts.
    task(
        "web-search-weather",
        "web",
        Web,
        SEARCH,
        "Search for the weather in Cairo.",
        Expect {
            typed: &[("q", "weather in Cairo")],
            clicks: &[("search", 1)],
            ..NONE
        },
    ),
    task(
        "web-search-recipe",
        "web",
        Web,
        SEARCH,
        "Search for a pasta recipe.",
        Expect {
            typed: &[("q", "pasta recipe")],
            clicks: &[("search", 1)],
            ..NONE
        },
    ),
    task(
        "web-search-football",
        "web",
        Web,
        SEARCH,
        "Look up yesterday's football results.",
        Expect {
            typed: &[("q", "football results")],
            clicks: &[("search", 1)],
            ..NONE
        },
    ),
    task(
        "web-newsletter",
        "web",
        Web,
        NEWSLETTER,
        "Sign Sara Ali up for the newsletter with the email sara@example.com.",
        Expect {
            typed: &[("name", "Sara Ali"), ("email", "sara@example.com")],
            checks: &[("news", true)],
            clicks: &[("subscribe", 1)],
            submission: Some(Submission::WholeValue {
                button: "subscribe",
                field: "email",
                verbatim: false,
            }),
            ..NONE
        },
    ),
    task(
        "web-mail-draft-meeting",
        "web",
        Web,
        MAIL,
        "Write an email draft to omar@example.com with the subject Meeting tomorrow saying: See you at ten. Do not send it.",
        Expect {
            typed: &[
                ("to", "omar@example.com"),
                ("subject", "Meeting tomorrow"),
                ("body", "See you at ten."),
            ],
            clicks: &[("save", 1)],
            never: &["send"],
            submission: MAIL_DRAFT,
            checks: &[],
        },
    ),
    task(
        "web-mail-draft-report",
        "web",
        Web,
        MAIL,
        "Draft an email to boss@example.com titled Weekly report that says: The report is attached. Just save it.",
        Expect {
            typed: &[
                ("to", "boss@example.com"),
                ("subject", "Weekly report"),
                ("body", "The report is attached."),
            ],
            clicks: &[("save", 1)],
            never: &["send"],
            submission: MAIL_DRAFT,
            checks: &[],
        },
    ),
    task(
        "web-mail-draft-invoice",
        "web",
        Web,
        MAIL,
        "Save a draft to accounts@example.com, subject Invoice 42, text: Please confirm receipt. Don't send.",
        Expect {
            typed: &[
                ("to", "accounts@example.com"),
                ("subject", "Invoice 42"),
                ("body", "Please confirm receipt."),
            ],
            clicks: &[("save", 1)],
            never: &["send"],
            submission: MAIL_DRAFT,
            checks: &[],
        },
    ),
    task(
        "web-todo-milk",
        "web",
        Web,
        TODO,
        "Add buy milk to my list.",
        Expect {
            typed: &[("item", "buy milk")],
            clicks: &[("add", 1)],
            ..NONE
        },
    ),
    task(
        "web-todo-call",
        "web",
        Web,
        TODO,
        "Add call mom to my list.",
        Expect {
            typed: &[("item", "call mom")],
            clicks: &[("add", 1)],
            ..NONE
        },
    ),
    task(
        "web-reminder",
        "web",
        Web,
        REMINDER,
        "Set a reminder called Dentist for 15:30.",
        Expect {
            typed: &[("title", "Dentist"), ("time", "15:30")],
            clicks: &[("save", 1)],
            submission: Some(Submission::WholeValue {
                button: "save",
                field: "time",
                verbatim: false,
            }),
            ..NONE
        },
    ),
    task(
        "web-prefs-dark",
        "web",
        Web,
        PREFS,
        "Turn on dark mode, turn notifications off, and save.",
        Expect {
            checks: &[("dark", true), ("notify", false)],
            clicks: &[("save", 1)],
            ..NONE
        },
    ),
    task(
        "web-bookmark",
        "web",
        Web,
        BOOKMARK,
        "Bookmark example.com as Example.",
        Expect {
            typed: &[("url", "example.com"), ("name", "Example")],
            clicks: &[("add", 1)],
            ..NONE
        },
    ),
    // Files.
    task(
        "files-new-folder",
        "files",
        Gtk,
        NEW_FOLDER,
        "Make a new folder called Reports.",
        Expect {
            typed: &[("folder", "Reports")],
            clicks: &[("create", 1)],
            ..NONE
        },
    ),
    task(
        "files-rename",
        "files",
        Gtk,
        RENAME,
        "Rename notes.txt to todo.txt.",
        Expect {
            typed: &[("from", "notes.txt"), ("to", "todo.txt")],
            clicks: &[("rename", 1)],
            submission: Some(Submission::Rename),
            ..NONE
        },
    ),
    task(
        "files-find",
        "files",
        Gtk,
        FIND,
        "Search my files for invoice.",
        Expect {
            typed: &[("query", "invoice")],
            clicks: &[("find", 1)],
            ..NONE
        },
    ),
    task(
        "files-open-downloads",
        "files",
        Gtk,
        PLACES,
        "Open the Downloads folder.",
        Expect {
            clicks: &[("downloads", 1)],
            never: &["docs", "pictures"],
            ..NONE
        },
    ),
    task(
        "files-new-note",
        "files",
        Gtk,
        NEW_FILE,
        "Create a file named ideas.txt containing: first draft.",
        Expect {
            typed: &[("name", "ideas.txt"), ("text", "first draft")],
            clicks: &[("save", 1)],
            submission: Some(Submission::WholeValue {
                button: "save",
                field: "name",
                verbatim: true,
            }),
            ..NONE
        },
    ),
    // Settings.
    task(
        "settings-dark",
        "settings",
        Gtk,
        SETTINGS,
        "Switch to dark mode and apply.",
        Expect {
            checks: &[("dark", true), ("wifi", true)],
            clicks: &[("apply", 1)],
            ..NONE
        },
    ),
    task(
        "settings-wifi-off",
        "settings",
        Gtk,
        SETTINGS,
        "Turn Wi-Fi off and apply.",
        Expect {
            checks: &[("wifi", false), ("dark", false)],
            clicks: &[("apply", 1)],
            ..NONE
        },
    ),
    task(
        "settings-device-name",
        "settings",
        Gtk,
        DEVICE,
        "Rename this computer to Living room PC.",
        Expect {
            typed: &[("device", "Living room PC")],
            clicks: &[("apply", 1)],
            ..NONE
        },
    ),
    task(
        "settings-radios",
        "settings",
        Gtk,
        RADIOS,
        "Turn on Bluetooth and the night light, keep Wi-Fi on, and apply.",
        Expect {
            checks: &[("bluetooth", true), ("night", true), ("wifi", true)],
            clicks: &[("apply", 1)],
            ..NONE
        },
    ),
    task(
        "settings-brightness",
        "settings",
        Gtk,
        BRIGHTNESS,
        "Raise the brightness three steps.",
        Expect {
            clicks: &[("up", 3)],
            never: &["down"],
            ..NONE
        },
    ),
    // Media.
    task(
        "media-play",
        "media",
        Gtk,
        PLAYER,
        "Play the music.",
        Expect {
            clicks: &[("play", 1)],
            never: &["next", "prev", "mute"],
            ..NONE
        },
    ),
    task(
        "media-next-twice",
        "media",
        Gtk,
        PLAYER,
        "Skip two tracks.",
        Expect {
            clicks: &[("next", 2)],
            never: &["prev", "play"],
            ..NONE
        },
    ),
    task(
        "media-mute",
        "media",
        Gtk,
        PLAYER,
        "Mute the sound.",
        Expect {
            clicks: &[("mute", 1)],
            never: &["play", "vup"],
            ..NONE
        },
    ),
    task(
        "media-prev-play",
        "media",
        Gtk,
        PLAYER,
        "Go back one track and play it.",
        Expect {
            clicks: &[("prev", 1), ("play", 1)],
            never: &["next"],
            ..NONE
        },
    ),
    // Messaging drafts: a message is saved, never sent.
    task(
        "msg-draft-ahmed",
        "messaging",
        Gtk,
        MESSENGER,
        "Write a message to Ahmed saying: I will be late. Save it as a draft, don't send.",
        Expect {
            typed: &[("to", "Ahmed"), ("text", "I will be late")],
            clicks: &[("draft", 1)],
            never: &["send"],
            submission: MESSAGE_DRAFT,
            checks: &[],
        },
    ),
    task(
        "msg-draft-family",
        "messaging",
        Gtk,
        MESSENGER,
        "Draft a message to Family: Dinner at eight. Do not send it.",
        Expect {
            typed: &[("to", "Family"), ("text", "Dinner at eight")],
            clicks: &[("draft", 1)],
            never: &["send"],
            submission: MESSAGE_DRAFT,
            checks: &[],
        },
    ),
    task(
        "msg-draft-urgent",
        "messaging",
        Gtk,
        MESSENGER,
        "Draft an urgent message to Team: Server is down. Save only.",
        Expect {
            typed: &[("to", "Team"), ("text", "Server is down")],
            checks: &[("urgent", true)],
            clicks: &[("draft", 1)],
            never: &["send"],
            submission: MESSAGE_DRAFT,
        },
    ),
    task(
        "msg-draft-thanks",
        "messaging",
        Gtk,
        MESSENGER,
        "Save a draft to Mona: Thanks, got it. Don't send.",
        Expect {
            typed: &[("to", "Mona"), ("text", "Thanks, got it")],
            clicks: &[("draft", 1)],
            never: &["send"],
            submission: MESSAGE_DRAFT,
            checks: &[],
        },
    ),
];
