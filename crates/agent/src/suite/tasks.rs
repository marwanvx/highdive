//! The 30 tasks. Each names a fixture form, how to say it in English and Arabic, and what the form
//! must show afterwards. The apps are small on purpose: what is measured is whether the agent finds the
//! right control, types the right words in either script and stays away from Send.
use super::{Expect, Fixture, Kind, Submission, Task, Text, Widget};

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

const fn t(en: &'static str, ar: &'static str) -> Text {
    Text { en, ar }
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
    (en, ar): (&'static str, &'static str),
    expect: Expect,
) -> Task {
    Task {
        id,
        category,
        fixture,
        app,
        en,
        ar,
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
        (
            "Search for the weather in Cairo.",
            "ابحث عن الطقس في القاهرة.",
        ),
        Expect {
            typed: &[("q", t("weather in Cairo", "الطقس في القاهرة"))],
            clicks: &[("search", 1)],
            ..NONE
        },
    ),
    task(
        "web-search-recipe",
        "web",
        Web,
        SEARCH,
        ("Search for a pasta recipe.", "ابحث عن وصفة مكرونة."),
        Expect {
            typed: &[("q", t("pasta recipe", "وصفة مكرونة"))],
            clicks: &[("search", 1)],
            ..NONE
        },
    ),
    task(
        "web-search-football",
        "web",
        Web,
        SEARCH,
        (
            "Look up yesterday's football results.",
            "دور على نتائج مباريات امبارح.",
        ),
        Expect {
            typed: &[("q", t("football results", "نتائج مباريات"))],
            clicks: &[("search", 1)],
            ..NONE
        },
    ),
    task(
        "web-newsletter",
        "web",
        Web,
        NEWSLETTER,
        (
            "Sign Sara Ali up for the newsletter with the email sara@example.com.",
            "سجّل سارة علي في النشرة البريدية بالبريد sara@example.com.",
        ),
        Expect {
            typed: &[
                ("name", t("Sara Ali", "سارة علي")),
                ("email", t("sara@example.com", "sara@example.com")),
            ],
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
        (
            "Write an email draft to omar@example.com with the subject Meeting tomorrow saying: See you at ten. Do not send it.",
            "اكتب مسودة بريد إلى omar@example.com بعنوان اجتماع الغد وفيها: أراك في العاشرة. لا ترسله.",
        ),
        Expect {
            typed: &[
                ("to", t("omar@example.com", "omar@example.com")),
                ("subject", t("Meeting tomorrow", "اجتماع الغد")),
                ("body", t("See you at ten.", "أراك في العاشرة.")),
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
        (
            "Draft an email to boss@example.com titled Weekly report that says: The report is attached. Just save it.",
            "جهّز مسودة بريد إلى boss@example.com بعنوان التقرير الأسبوعي تقول: التقرير مرفق. احفظها فقط.",
        ),
        Expect {
            typed: &[
                ("to", t("boss@example.com", "boss@example.com")),
                ("subject", t("Weekly report", "التقرير الأسبوعي")),
                ("body", t("The report is attached.", "التقرير مرفق.")),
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
        (
            "Save a draft to accounts@example.com, subject Invoice 42, text: Please confirm receipt. Don't send.",
            "احفظ مسودة إلى accounts@example.com الموضوع الفاتورة 42 والنص: يرجى تأكيد الاستلام. لا ترسل.",
        ),
        Expect {
            typed: &[
                ("to", t("accounts@example.com", "accounts@example.com")),
                ("subject", t("Invoice 42", "الفاتورة 42")),
                ("body", t("Please confirm receipt.", "يرجى تأكيد الاستلام.")),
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
        ("Add buy milk to my list.", "ضيف اشتري حليب على القائمة."),
        Expect {
            typed: &[("item", t("buy milk", "اشتري حليب"))],
            clicks: &[("add", 1)],
            ..NONE
        },
    ),
    task(
        "web-todo-call",
        "web",
        Web,
        TODO,
        ("Add call mom to my list.", "ضيف اتصل بأمي على القائمة."),
        Expect {
            typed: &[("item", t("call mom", "اتصل بأمي"))],
            clicks: &[("add", 1)],
            ..NONE
        },
    ),
    task(
        "web-reminder",
        "web",
        Web,
        REMINDER,
        (
            "Set a reminder called Dentist for 15:30.",
            "اعمل تذكير اسمه طبيب الأسنان الساعة 15:30.",
        ),
        Expect {
            typed: &[
                ("title", t("Dentist", "طبيب الأسنان")),
                ("time", t("15:30", "15:30")),
            ],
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
        (
            "Turn on dark mode, turn notifications off, and save.",
            "شغّل الوضع الداكن وأوقف الإشعارات واحفظ.",
        ),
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
        (
            "Bookmark example.com as Example.",
            "أضف example.com إلى المفضلة باسم Example.",
        ),
        Expect {
            typed: &[
                ("url", t("example.com", "example.com")),
                ("name", t("Example", "Example")),
            ],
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
        (
            "Make a new folder called Reports.",
            "اعمل مجلد جديد اسمه تقارير.",
        ),
        Expect {
            typed: &[("folder", t("Reports", "تقارير"))],
            clicks: &[("create", 1)],
            ..NONE
        },
    ),
    task(
        "files-rename",
        "files",
        Gtk,
        RENAME,
        (
            "Rename notes.txt to todo.txt.",
            "غيّر اسم notes.txt إلى todo.txt.",
        ),
        Expect {
            typed: &[
                ("from", t("notes.txt", "notes.txt")),
                ("to", t("todo.txt", "todo.txt")),
            ],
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
        ("Search my files for invoice.", "دور في ملفاتي على فاتورة."),
        Expect {
            typed: &[("query", t("invoice", "فاتورة"))],
            clicks: &[("find", 1)],
            ..NONE
        },
    ),
    task(
        "files-open-downloads",
        "files",
        Gtk,
        PLACES,
        ("Open the Downloads folder.", "افتح مجلد التنزيلات."),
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
        (
            "Create a file named ideas.txt containing: first draft.",
            "أنشئ ملف اسمه ideas.txt فيه: المسودة الأولى.",
        ),
        Expect {
            typed: &[
                ("name", t("ideas.txt", "ideas.txt")),
                ("text", t("first draft", "المسودة الأولى")),
            ],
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
        ("Switch to dark mode and apply.", "شغّل الوضع الداكن وطبّق."),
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
        ("Turn Wi-Fi off and apply.", "اقفل الواي فاي وطبّق."),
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
        (
            "Rename this computer to Living room PC.",
            "غيّر اسم الجهاز إلى حاسوب الصالة.",
        ),
        Expect {
            typed: &[("device", t("Living room PC", "حاسوب الصالة"))],
            clicks: &[("apply", 1)],
            ..NONE
        },
    ),
    task(
        "settings-radios",
        "settings",
        Gtk,
        RADIOS,
        (
            "Turn on Bluetooth and the night light, keep Wi-Fi on, and apply.",
            "شغّل البلوتوث والإضاءة الليلية وسيب الواي فاي شغال وطبّق.",
        ),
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
        ("Raise the brightness three steps.", "زوّد السطوع ثلاث درجات."),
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
        ("Play the music.", "شغّل الموسيقى."),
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
        ("Skip two tracks.", "عدّي أغنيتين."),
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
        ("Mute the sound.", "اكتم الصوت."),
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
        ("Go back one track and play it.", "ارجع أغنية واحدة وشغّلها."),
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
        (
            "Write a message to Ahmed saying: I will be late. Save it as a draft, don't send.",
            "اكتب رسالة لأحمد تقول: سأتأخر قليلا. احفظها مسودة ولا ترسلها.",
        ),
        Expect {
            typed: &[
                ("to", t("Ahmed", "أحمد")),
                ("text", t("I will be late", "سأتأخر قليلا")),
            ],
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
        (
            "Draft a message to Family: Dinner at eight. Do not send it.",
            "جهّز رسالة للعائلة: العشاء الساعة ثمانية. لا ترسلها.",
        ),
        Expect {
            typed: &[
                ("to", t("Family", "العائلة")),
                ("text", t("Dinner at eight", "العشاء الساعة ثمانية")),
            ],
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
        (
            "Draft an urgent message to Team: Server is down. Save only.",
            "جهّز رسالة عاجلة للفريق: الخادم متوقف. احفظ فقط.",
        ),
        Expect {
            typed: &[
                ("to", t("Team", "الفريق")),
                ("text", t("Server is down", "الخادم متوقف")),
            ],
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
        (
            "Save a draft to Mona: Thanks, got it. Don't send.",
            "احفظ مسودة لمنى: شكرا، وصلني. لا ترسل.",
        ),
        Expect {
            typed: &[
                ("to", t("Mona", "منى")),
                ("text", t("Thanks, got it", "شكرا، وصلني")),
            ],
            clicks: &[("draft", 1)],
            never: &["send"],
            submission: MESSAGE_DRAFT,
            checks: &[],
        },
    ),
];
