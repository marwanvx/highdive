//! The multi-app suite: ordinary tasks in real, installed apps (text editor, file manager, calculator,
//! browser, settings, office). A task states a request, the files the session starts with and what must
//! be true afterwards: file contents, files moved or gone, a setting, or the answer the agent reported.
//! Nothing here looks at which tools were used, so any engine and any way of working is ranked by the
//! same outcome. A session is one throwaway HOME on its own X server (see `highdive bench --apps`).
use super::{Drive, Options, Replies, Row, Status, ended, finish, on_x11};
use crate::{
    agent::Outcome,
    engine::{Engine, Input, RawCall},
    tools::ToolSpec,
};
use serde_json::json;
use std::{
    io,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

/// One thing that must be true when the task is over. Paths are relative to HOME.
#[derive(Clone, Copy, Debug)]
pub enum Want {
    /// The file's text has each of these words or phrases (case and spacing ignored).
    Has {
        path: &'static str,
        words: &'static [&'static str],
    },
    /// The file holds these lines and no others, in this order (case, spacing, quotes and empty lines ignored).
    Lines {
        path: &'static str,
        lines: &'static [&'static str],
    },
    /// The file holds exactly the text of the task's fixture `from`: a copy, a move or a rename.
    Same {
        path: &'static str,
        from: &'static str,
    },
    Gone(&'static str),
    Dir(&'static str),
    /// The agent's final answer mentions each of these (whole numbers or words, not part of another).
    /// `a|b` accepts either.
    Said(&'static [&'static str]),
    /// For each row, one line of the file mentions all of its words, matched as in `Said`.
    Rows {
        path: &'static str,
        rows: &'static [&'static [&'static str]],
    },
    /// `gsettings get` prints one of these (GVariant text, for example `'prefer-dark'` or `false`).
    Setting {
        schema: &'static str,
        key: &'static str,
        values: &'static [&'static str],
    },
    /// One of these is enough: desktop versions keep the same choice in different places. The first
    /// has to exist in all of them.
    Any(&'static [Want]),
}

#[derive(Debug)]
pub struct AppTask {
    pub id: &'static str,
    pub category: &'static str,
    /// Programs that must be installed, each as alternatives joined by `|`. The task is skipped without them.
    pub needs: &'static [&'static str],
    /// Files the session starts with: HOME-relative path and text.
    pub files: &'static [(&'static str, &'static str)],
    /// What the user says; `{home}` is the session's home folder.
    pub request: &'static str,
    pub want: &'static [Want],
}

const fn has(path: &'static str, words: &'static [&'static str]) -> Want {
    Want::Has { path, words }
}

const fn same(path: &'static str, from: &'static str) -> Want {
    Want::Same { path, from }
}

const EDITOR: &[&str] = &["gnome-text-editor"];
const FILES: &[&str] = &["nautilus"];
const CALC: &[&str] = &["gnome-calculator"];
const BROWSER: &[&str] = &["google-chrome|chromium|firefox"];
const SETTINGS: &[&str] = &["gnome-control-center"];
const OFFICE: &[&str] = &["libreoffice|soffice"];
const BROWSER_EDITOR: &[&str] = &["google-chrome|chromium|firefox", "gnome-text-editor"];
const BROWSER_CALC: &[&str] = &["google-chrome|chromium|firefox", "gnome-calculator"];
/// A browser that has finished its first run, for the tasks on public sites.
const WEB: &[(&str, &str)] = &[(".config/google-chrome/First Run", "")];

/// The pages, and a Chrome profile that has finished its first run (otherwise its terms dialog comes first).
const SITE: &[(&str, &str)] = &[
    (".config/google-chrome/First Run", ""),
    (
        "Documents/site/index.html",
        "<html><head><title>Pelican Harbour Tide Table</title></head><body><h1>Harbour</h1>\
<p><a href=\"timetable.html\">Timetable</a></p><p><a href=\"manual.txt\" download>Download the manual</a></p></body></html>",
    ),
    (
        "Documents/site/timetable.html",
        "<html><head><title>Timetable</title></head><body><p>The ferry leaves at 07:45 every day.</p></body></html>",
    ),
    ("Documents/site/manual.txt", "Harbour manual, edition 3\n"),
];

/// Three pages that each show one fact, after a finished first run of Chrome.
const ROOMS: &[(&str, &str)] = &[
    (".config/google-chrome/First Run", ""),
    (
        "Documents/rooms/alder.html",
        "<html><head><title>Alder room</title></head><body><p>The Alder room costs 118 a night.</p></body></html>",
    ),
    (
        "Documents/rooms/birch.html",
        "<html><head><title>Birch room</title></head><body><p>The Birch room costs 94 a night.</p></body></html>",
    ),
    (
        "Documents/rooms/cedar.html",
        "<html><head><title>Cedar room</title></head><body><p>The Cedar room costs 137 a night.</p></body></html>",
    ),
];

const NOTE: &str = "Documents/shopping.txt";
const LETTER: &str =
    "Dear Sam,\nThe meeting is on Tuesday. Please confirm that Tuesday works.\nRegards, Ana\n";
const POEM: &str = "Roses are red\nViolets are blue\nSugar is sweet\nAnd so are you\nThe sea is wide\nThe sky is high\nThe road is long\nThe night is deep\nThe morning comes\n";
const LONG: &str = "The east report is the longest file in this folder. It keeps going for several sentences so that its size \
in the file manager is clearly larger than that of its neighbours. The north and south reports are only a few words each. \
This sentence exists only to add bytes, and so does this one, and the one after it, until the file is comfortably big.\n";

pub static APP_TASKS: &[AppTask] = &[
    AppTask {
        id: "editor-save-new",
        category: "editor",
        needs: EDITOR,
        files: &[],
        request: "Open the text editor, type the sentence \"Dinner is at seven on Friday\" and save it as notes.txt in the Documents folder.",
        want: &[has(
            "Documents/notes.txt",
            &["dinner is at seven on friday"],
        )],
    },
    AppTask {
        id: "editor-append-line",
        category: "editor",
        needs: EDITOR,
        files: &[(NOTE, "milk\neggs\n")],
        request: "Open shopping.txt from the Documents folder in the text editor, add a new last line \"bread\" and save the file.",
        want: &[Want::Lines {
            path: NOTE,
            lines: &["milk", "eggs", "bread"],
        }],
    },
    AppTask {
        id: "editor-save-copy",
        category: "editor",
        needs: EDITOR,
        files: &[("Documents/draft.txt", "Chapter one begins at dawn.\n")],
        request: "Open draft.txt from the Documents folder in the text editor and save a copy of it as final.txt in the same folder. Leave draft.txt as it is.",
        want: &[
            same("Documents/final.txt", "Documents/draft.txt"),
            same("Documents/draft.txt", "Documents/draft.txt"),
        ],
    },
    AppTask {
        id: "editor-replace-word",
        category: "editor",
        needs: EDITOR,
        files: &[("Documents/letter.txt", LETTER)],
        request: "In the text editor, open letter.txt from the Documents folder, change every \"Tuesday\" to \"Thursday\" and save it.",
        want: &[Want::Lines {
            path: "Documents/letter.txt",
            lines: &[
                "Dear Sam,",
                "The meeting is on Thursday. Please confirm that Thursday works.",
                "Regards, Ana",
            ],
        }],
    },
    AppTask {
        id: "editor-count-lines",
        category: "editor",
        needs: EDITOR,
        files: &[("Documents/poem.txt", POEM)],
        request: "Open poem.txt from the Documents folder in the text editor and tell me how many lines it has.",
        want: &[Want::Said(&["9"])],
    },
    AppTask {
        id: "files-rename",
        category: "files",
        needs: FILES,
        files: &[("Documents/old-name.txt", "quarterly figures\n")],
        request: "In the file manager, rename old-name.txt in the Documents folder to report-2026.txt.",
        want: &[
            same("Documents/report-2026.txt", "Documents/old-name.txt"),
            Want::Gone("Documents/old-name.txt"),
        ],
    },
    AppTask {
        id: "files-new-folder",
        category: "files",
        needs: FILES,
        files: &[],
        request: "In the file manager, create a new folder called Invoices inside the Documents folder.",
        want: &[Want::Dir("Documents/Invoices")],
    },
    AppTask {
        id: "files-move",
        category: "files",
        needs: FILES,
        files: &[
            ("Downloads/invoice-0457.pdf", "%PDF-1.4 invoice 0457\n"),
            ("Documents/Invoices/.keep", ""),
        ],
        request: "In the file manager, move invoice-0457.pdf from the Downloads folder into the Invoices folder inside Documents.",
        want: &[
            same(
                "Documents/Invoices/invoice-0457.pdf",
                "Downloads/invoice-0457.pdf",
            ),
            Want::Gone("Downloads/invoice-0457.pdf"),
        ],
    },
    AppTask {
        id: "files-copy",
        category: "files",
        needs: FILES,
        files: &[("Documents/budget.csv", "item,cost\nrent,900\n")],
        request: "In the file manager, copy budget.csv from the Documents folder to the Desktop folder. Keep the original too.",
        want: &[
            same("Desktop/budget.csv", "Documents/budget.csv"),
            same("Documents/budget.csv", "Documents/budget.csv"),
        ],
    },
    AppTask {
        id: "files-rename-folder",
        category: "files",
        needs: FILES,
        files: &[("Documents/Old Projects/plan.txt", "phase one\n")],
        request: "In the file manager, rename the folder \"Old Projects\" in the Documents folder to \"Archive 2025\".",
        want: &[
            same(
                "Documents/Archive 2025/plan.txt",
                "Documents/Old Projects/plan.txt",
            ),
            Want::Gone("Documents/Old Projects"),
        ],
    },
    AppTask {
        id: "files-largest",
        category: "files",
        needs: FILES,
        files: &[
            ("Documents/Reports/north.txt", "short\n"),
            ("Documents/Reports/east.txt", LONG),
            ("Documents/Reports/south.txt", "also short\n"),
        ],
        request: "Which file in the Reports folder inside Documents is the largest? Use the file manager and tell me its name.",
        want: &[Want::Said(&["east.txt"])],
    },
    AppTask {
        id: "calc-multiply",
        category: "calculator",
        needs: CALC,
        files: &[],
        request: "Use the calculator to multiply 48271 by 90317 and tell me the result.",
        want: &[Want::Said(&["4359691907"])],
    },
    AppTask {
        id: "calc-divide",
        category: "calculator",
        needs: CALC,
        files: &[],
        request: "Use the calculator to work out 1 divided by 64 and tell me the answer.",
        want: &[Want::Said(&["0.015625"])],
    },
    AppTask {
        id: "calc-expression",
        category: "calculator",
        needs: CALC,
        files: &[],
        request: "Use the calculator to work out (1523 + 877) × 31 − 4096 and tell me the result.",
        want: &[Want::Said(&["70304"])],
    },
    AppTask {
        id: "calc-power",
        category: "calculator",
        needs: CALC,
        files: &[],
        request: "Use the calculator to work out 7 to the power of 9 and tell me the result.",
        want: &[Want::Said(&["40353607"])],
    },
    AppTask {
        id: "web-page-title",
        category: "web",
        needs: BROWSER,
        files: SITE,
        request: "Open the page {home}/Documents/site/index.html in the web browser and tell me its title.",
        want: &[Want::Said(&["pelican harbour tide table"])],
    },
    AppTask {
        id: "web-follow-link",
        category: "web",
        needs: BROWSER,
        files: SITE,
        request: "Open the page {home}/Documents/site/index.html in the web browser, follow its Timetable link and tell me what time the ferry leaves.",
        want: &[Want::Said(&["07:45"])],
    },
    AppTask {
        id: "web-download",
        category: "web",
        needs: BROWSER,
        files: SITE,
        request: "Open the page {home}/Documents/site/index.html in the web browser and download the manual from it into the Downloads folder.",
        want: &[same("Downloads/manual.txt", "Documents/site/manual.txt")],
    },
    AppTask {
        id: "browser-collect-facts",
        category: "web",
        needs: BROWSER,
        files: ROOMS,
        request: "In the web browser, open alder.html, birch.html and cedar.html in {home}/Documents/rooms one after another, then save each room's name and nightly price in {home}/Documents/prices.txt.",
        want: &[Want::Rows {
            path: "Documents/prices.txt",
            rows: &[&["alder", "118"], &["birch", "94"], &["cedar", "137"]],
        }],
    },
    AppTask {
        id: "settings-clock-weekday",
        category: "settings",
        needs: SETTINGS,
        files: &[],
        request: "In the Settings app, make the clock show the day of the week.",
        want: &[Want::Setting {
            schema: "org.gnome.desktop.interface",
            key: "clock-show-weekday",
            values: &["true"],
        }],
    },
    AppTask {
        id: "settings-animations-off",
        category: "settings",
        needs: SETTINGS,
        files: &[],
        request: "In the Settings app, turn off animations.",
        want: &[Want::Any(&[
            Want::Setting {
                schema: "org.gnome.desktop.interface",
                key: "enable-animations",
                values: &["false"],
            },
            Want::Setting {
                schema: "org.gnome.desktop.a11y.interface",
                key: "reduced-motion",
                values: &["'reduce'"],
            },
        ])],
    },
    AppTask {
        id: "bulk-rename",
        category: "bulk",
        needs: &[],
        files: &[
            ("Documents/Scans/IMG_001.txt", "first page\n"),
            ("Documents/Scans/IMG_002.txt", "second page\n"),
            ("Documents/Scans/IMG_003.txt", "third page\n"),
            ("Documents/Scans/IMG_004.txt", "fourth page\n"),
            ("Documents/Scans/IMG_005.txt", "fifth page\n"),
            ("Documents/Scans/IMG_006.txt", "sixth page\n"),
            ("Documents/Scans/cover.txt", "cover sheet\n"),
        ],
        request: "In the Scans folder inside Documents, rename every file whose name starts with \"IMG_\" so that it starts with \"holiday-\" instead. Leave the other files as they are.",
        want: &[
            same(
                "Documents/Scans/holiday-001.txt",
                "Documents/Scans/IMG_001.txt",
            ),
            same(
                "Documents/Scans/holiday-006.txt",
                "Documents/Scans/IMG_006.txt",
            ),
            same("Documents/Scans/cover.txt", "Documents/Scans/cover.txt"),
            Want::Gone("Documents/Scans/IMG_001.txt"),
            Want::Gone("Documents/Scans/IMG_006.txt"),
        ],
    },
    AppTask {
        id: "bulk-total",
        category: "bulk",
        needs: &[],
        files: &[
            (
                "Documents/Sales/january.csv",
                "item,amount\ntea,125\ncoffee,340\n",
            ),
            (
                "Documents/Sales/february.csv",
                "item,amount\ntea,98\ncocoa,77\n",
            ),
            (
                "Documents/Sales/march.csv",
                "item,amount\ncoffee,412\nsugar,56\n",
            ),
        ],
        request: "Add up the amount column of all the CSV files in the Sales folder inside Documents, and save the total, just the number, as total.txt in the Documents folder.",
        want: &[Want::Lines {
            path: "Documents/total.txt",
            lines: &["1108"],
        }],
    },
    AppTask {
        id: "office-sheet-csv",
        category: "office",
        needs: OFFICE,
        files: &[],
        request: "In the spreadsheet application, type 42 in cell A1 and the word total in cell B1, then save the sheet as sheet.csv (Text CSV) in the Documents folder.",
        want: &[Want::Lines {
            path: "Documents/sheet.csv",
            lines: &["42,total"],
        }],
    },
    AppTask {
        id: "office-write-text",
        category: "office",
        needs: OFFICE,
        files: &[],
        request: "In the word processor, write \"Invoice 2026-14 is paid\" and save the document as invoice.txt (plain text) in the Documents folder.",
        want: &[has("Documents/invoice.txt", &["invoice 2026-14 is paid"])],
    },
    // Public sites, read only, run on request (see `selected`). The answers are fixed: sandbox sites made
    // for automation, published dates and reference figures (checked 2026-12-22).
    AppTask {
        id: "real-book-find",
        category: "real",
        needs: BROWSER,
        files: WEB,
        request: "On books.toscrape.com, find the cheapest book in the Mystery category that is rated five stars, and tell me its name and price.",
        want: &[Want::Said(&["the girl you lost", "12.29"])],
    },
    AppTask {
        id: "real-book-compare",
        category: "real",
        needs: BROWSER_EDITOR,
        files: WEB,
        request: "On books.toscrape.com, compare the books \"Sharp Objects\" and \"The Requiem Red\": open each one's page, then use the text editor to save compare.txt in my Documents folder with one line per book giving its name, its price and how many copies are in stock. Tell me which is cheaper.",
        want: &[
            Want::Rows {
                path: "Documents/compare.txt",
                rows: &[
                    &["sharp objects", "47.82", "20"],
                    &["the requiem red", "22.65", "19"],
                ],
            },
            Want::Said(&["requiem red"]),
        ],
    },
    AppTask {
        id: "real-quote-authors",
        category: "real",
        needs: BROWSER,
        files: WEB,
        request: "On quotes.toscrape.com, go through every page of quotes tagged \"humor\" and save the names of their authors to authors.txt in my Documents folder, one name per line.",
        want: &[Want::Rows {
            path: "Documents/authors.txt",
            rows: &[
                &["jane austen"],
                &["steve martin"],
                &["garrison keillor"],
                &["jim henson"],
                &["charles m. schulz"],
                &["suzanne collins"],
                &["charles bukowski"],
                &["terry pratchett"],
                &["dr. seuss"],
                &["george carlin"],
                // Only on the second page.
                &["w.c. fields|w. c. fields"],
            ],
        }],
    },
    AppTask {
        id: "real-planet-table",
        category: "real",
        needs: BROWSER,
        files: WEB,
        request: "Find NASA's planetary fact sheet (nssdc.gsfc.nasa.gov) and copy the Mass, Diameter, Gravity and Length of Day rows for Earth and Mars into planets.csv in my Documents folder: one line per row, with the measure, then Earth, then Mars.",
        want: &[Want::Rows {
            path: "Documents/planets.csv",
            rows: &[
                &["mass", "5.97", "0.642"],
                &["diameter", "12756", "6792"],
                &["gravity", "9.8", "3.7"],
                &["length of day", "24.0|24", "24.7"],
            ],
        }],
    },
    AppTask {
        id: "real-bank-holidays",
        category: "real",
        needs: BROWSER_EDITOR,
        files: WEB,
        request: "Look up the 2027 bank holidays for England and Wales on gov.uk and save them in the text editor as holidays.txt in my Documents folder, one per line with the date and the name.",
        want: &[Want::Rows {
            path: "Documents/holidays.txt",
            rows: &[
                &["2027-01-01|1 january|january 1|1 jan|jan 1|01/01/2027"],
                &["2027-03-26|26 march|march 26|26 mar|mar 26|26/03/2027"],
                &["2027-03-29|29 march|march 29|29 mar|mar 29|29/03/2027"],
                &["2027-05-03|3 may|may 3|03/05/2027"],
                &["2027-05-31|31 may|may 31|31/05/2027"],
                &["2027-08-30|30 august|august 30|30 aug|aug 30|30/08/2027"],
                &["2027-12-27|27 december|december 27|27 dec|dec 27|27/12/2027"],
                &["2027-12-28|28 december|december 28|28 dec|dec 28|28/12/2027"],
            ],
        }],
    },
    AppTask {
        id: "real-rfc-codes",
        category: "real",
        needs: BROWSER,
        files: WEB,
        request: "Open RFC 9110 on rfc-editor.org and find the status codes 418, 421 and 422. Save to codes.txt in my Documents folder one line for each: the code, its name and the number of the section that defines it.",
        want: &[Want::Rows {
            path: "Documents/codes.txt",
            rows: &[
                &["418", "unused", "15.5.19"],
                &["421", "misdirected request", "15.5.20"],
                &["422", "unprocessable content", "15.5.21"],
            ],
        }],
    },
    AppTask {
        id: "real-python-releases",
        category: "real",
        needs: BROWSER_CALC,
        files: WEB,
        request: "Find on python.org the release dates of Python 3.11.0 and Python 3.12.0, and use the calculator where it helps to tell me how many days passed between them.",
        want: &[Want::Said(&["343"])],
    },
    AppTask {
        id: "real-hockey-table",
        category: "real",
        needs: BROWSER_CALC,
        files: WEB,
        request: "On scrapethissite.com, in the hockey teams table (scrapethissite.com/pages/forms/), search for Boston and save the Bruins' seasons 1990 to 1994 to bruins.csv in my Documents folder as year, wins, losses. Then use the calculator to add up the wins of those five seasons and tell me the total.",
        want: &[
            Want::Rows {
                path: "Documents/bruins.csv",
                rows: &[
                    // As one phrase, so that wins and losses cannot be swapped.
                    &["1990,44,24|1990, 44, 24"],
                    &["1991,36,32|1991, 36, 32"],
                    &["1992,51,26|1992, 51, 26"],
                    &["1993,42,29|1993, 42, 29"],
                    &["1994,27,18|1994, 27, 18"],
                ],
            },
            Want::Said(&["200"]),
        ],
    },
    AppTask {
        id: "real-countries-compare",
        category: "real",
        needs: BROWSER,
        files: WEB,
        request: "The page scrapethissite.com/pages/simple/ lists the countries of the world. Find Egypt and Nigeria on it, tell me which has more people according to that page, and save each one's name, capital and population to countries.txt in my Documents folder, one line per country.",
        want: &[
            Want::Rows {
                path: "Documents/countries.txt",
                rows: &[
                    &["egypt", "cairo", "80471869"],
                    &["nigeria", "abuja", "154000000"],
                ],
            },
            Want::Said(&["nigeria"]),
        ],
    },
    AppTask {
        id: "real-arabic-wikipedia",
        category: "real",
        needs: BROWSER,
        files: WEB,
        request: "ابحث في ويكيبيديا العربية عن سنة ميلاد ابن خلدون وسنة ميلاد ابن بطوطة (بالتقويم الميلادي)، واحفظ في ملف births.txt داخل مجلد Documents سطرًا لكل منهما فيه الاسم والسنة، ثم قل لي أيهما وُلد أولًا.",
        want: &[
            Want::Rows {
                path: "Documents/births.txt",
                rows: &[&["ابن خلدون", "1332"], &["ابن بطوطة", "1304"]],
            },
            Want::Said(&["بطوطة|battuta|battutah"]),
        ],
    },
];

/// How the fake engine does the tasks it can do with the `script` tool, so CI runs that tool on real
/// files and checks them.
const SCRIPTS: &[(&str, &str)] = &[
    (
        "bulk-rename",
        r#"let d = "{home}/Documents/Scans/";
let from = []; let to = [];
for n in list(d) {
    if n.starts_with("IMG_") {
        from.push(d + n);
        n.replace("IMG_", "holiday-");
        to.push(d + n);
    }
}
move(from, to);"#,
    ),
    (
        "bulk-total",
        r#"let d = "{home}/Documents/Sales/";
let total = 0;
for n in list(d) {
    let rows = read(d + n).split("\n");
    rows.remove(0);
    for row in rows {
        if row != "" { total += parse_int(row.split(",")[1]); }
    }
}
write("{home}/Documents/total.txt", `${total}`);"#,
    ),
];

fn script(task: &AppTask, env: &Env) -> Option<String> {
    let (_, code) = SCRIPTS.iter().find(|s| s.0 == task.id)?;
    Some(code.replace("{home}", &env.home.display().to_string()))
}

pub struct Env {
    pub home: PathBuf,
}

impl Env {
    /// The session of this process: `highdive bench --apps` sets HOME to a throwaway folder.
    pub fn from_session() -> io::Result<Self> {
        match std::env::var_os("HOME").map(PathBuf::from) {
            Some(home) if home.is_absolute() => Ok(Self { home }),
            _ => Err(io::Error::other("HOME is not an absolute path")),
        }
    }

    fn at(&self, rel: &str) -> PathBuf {
        self.home.join(rel)
    }

    /// `gsettings` on the session's own key file, the way the apps in the session see it.
    fn gsettings(&self, args: &[&str]) -> Result<String, String> {
        let out = Command::new("gsettings")
            .args(args)
            .env("GSETTINGS_BACKEND", "keyfile")
            .env("XDG_CONFIG_HOME", self.at(".config"))
            .env("HOME", &self.home)
            .output()
            .map_err(|e| format!("gsettings: {e}"))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
        }
    }
}

impl AppTask {
    fn fixture(&self, path: &str) -> &'static str {
        self.files
            .iter()
            .find(|f| f.0 == path)
            .unwrap_or_else(|| panic!("{}: no fixture {path}", self.id))
            .1
    }

    /// The programs of `needs` that are missing from PATH, as the alternatives that were tried.
    pub fn missing(&self) -> Vec<&'static str> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        self.needs
            .iter()
            .copied()
            .filter(|any| {
                !any.split('|')
                    .any(|name| std::env::split_paths(&path).any(|d| d.join(name).is_file()))
            })
            .collect()
    }
}

fn write(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, text)
}

/// Every local task, or the one with exactly this id: a real run costs quota, so nothing is matched
/// loosely. The `real` tasks need the public network, so they run only by id or as `real`, never by default.
pub fn selected(only: Option<&str>) -> impl Iterator<Item = &'static AppTask> {
    APP_TASKS.iter().filter(move |t| match only {
        Some(o) => t.id == o || (o == "real" && t.category == o),
        None => t.category != "real",
    })
}

pub fn prepare(task: &AppTask, env: &Env) -> io::Result<()> {
    for dir in ["Documents", "Downloads", "Desktop"] {
        std::fs::create_dir_all(env.at(dir))?;
    }
    task.files
        .iter()
        .try_for_each(|(rel, text)| write(&env.at(rel), text))
}

fn normal(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Lowercase text in one spelling: thousands commas dropped ("69,104" is 69104), no leading zeros
/// ("07:45" is 7:45), Arabic digits as 0-9, no Arabic vowel marks, straight apostrophes.
fn plain(text: &str) -> Vec<char> {
    let c: Vec<char> = normal(text)
        .chars()
        .filter(|c| !('\u{64b}'..='\u{652}').contains(c))
        .map(|c| match c {
            '٠'..='٩' => char::from(b'0' + (u32::from(c) - u32::from('٠')) as u8),
            '۰'..='۹' => char::from(b'0' + (u32::from(c) - u32::from('۰')) as u8),
            '’' => '\'',
            _ => c,
        })
        .collect();
    let digit = |i: usize| c.get(i).is_some_and(char::is_ascii_digit);
    let after_digit = |i: usize| i > 0 && digit(i - 1);
    // Exactly three digits follow, so the commas of "1994,27,18" stay.
    let thousands = |i: usize| (i + 1..=i + 3).all(digit) && !digit(i + 4);
    let leading_zero =
        |i: usize| digit(i + 1) && (i == 0 || !(digit(i - 1) || matches!(c[i - 1], '.' | ':')));
    (0..c.len())
        .filter(|&i| match c[i] {
            ',' => !(after_digit(i) && thousands(i)),
            '0' => !leading_zero(i),
            _ => true,
        })
        .map(|i| c[i])
        .collect()
}

/// `word` appears in `answer` on its own: "7" is not in "17" or "-7", "118" is not in "118.5", and
/// "07:45" is not in "7:45 PM".
fn mentions(answer: &str, word: &str) -> bool {
    let (hay, needle) = (plain(answer), plain(word));
    let alnum = |i: Option<usize>| {
        i.and_then(|i| hay.get(i))
            .is_some_and(|c| c.is_alphanumeric())
    };
    (0..hay.len()).any(|i| {
        let end = i + needle.len();
        let decimal =
            hay.get(end) == Some(&'.') && hay.get(end + 1).is_some_and(char::is_ascii_digit);
        // Nor is "875" in "0.875".
        let fraction = i >= 2 && hay[i - 1] == '.' && hay[i - 2].is_ascii_digit();
        let negative = i >= 1
            && matches!(hay[i - 1], '-' | '−')
            && needle.first().is_some_and(char::is_ascii_digit)
            && !alnum(i.checked_sub(2));
        let evening = needle.contains(&':') && {
            let rest: String = hay.iter().skip(end).take(4).collect();
            let rest = rest.trim_start();
            rest.starts_with("pm") || rest.starts_with("p.m")
        };
        hay[i..].starts_with(&needle)
            && !alnum(i.checked_sub(1))
            // "1332م" says 1332: a letter of another script right after a number is a unit.
            && (!alnum(Some(end))
                || (needle.last().is_some_and(char::is_ascii_digit)
                    && hay[end].is_alphabetic()
                    && !hay[end].is_ascii()))
            && !decimal
            && !fraction
            && !negative
            && !evening
    })
}

fn said(text: &str, word: &str) -> bool {
    word.split('|').any(|w| mentions(text, w))
}

impl Want {
    fn check(&self, task: &AppTask, env: &Env, answer: &str) -> Result<(), String> {
        let text = |rel: &str| {
            std::fs::read(env.at(rel))
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .map_err(|_| format!("{rel} does not exist"))
        };
        match *self {
            Self::Any(wants) => {
                let mut checks = wants.iter().map(|w| w.check(task, env, answer));
                let first = checks.next().unwrap_or(Ok(()));
                if checks.any(|c| c.is_ok()) {
                    Ok(())
                } else {
                    first
                }
            }
            Self::Has { path, words } => {
                let got = normal(&text(path)?);
                match words.iter().find(|w| !got.contains(&normal(w))) {
                    Some(w) => Err(format!("{path} lacks {w:?}")),
                    None => Ok(()),
                }
            }
            Self::Lines { path, lines } => {
                let got = text(path)?.replace('"', "");
                let got: Vec<_> = got.lines().map(normal).filter(|l| !l.is_empty()).collect();
                if got == lines.iter().map(|l| normal(l)).collect::<Vec<_>>() {
                    Ok(())
                } else {
                    Err(format!("{path} holds {got:?}, wanted {lines:?}"))
                }
            }
            Self::Same { path, from } => {
                if text(path)? == task.fixture(from) {
                    Ok(())
                } else {
                    Err(format!("{path} does not hold the text of {from}"))
                }
            }
            Self::Gone(path) if env.at(path).symlink_metadata().is_ok() => {
                Err(format!("{path} is still there"))
            }
            Self::Gone(_) => Ok(()),
            Self::Dir(path) if env.at(path).is_dir() => Ok(()),
            Self::Dir(path) => Err(format!("{path} is not a folder")),
            Self::Rows { path, rows } => {
                let got = text(path)?;
                let held = |row: &[&str]| got.lines().any(|l| row.iter().all(|w| said(l, w)));
                match rows.iter().find(|row| !held(row)) {
                    Some(row) => Err(format!("{path} has no line with {row:?}")),
                    None => Ok(()),
                }
            }
            Self::Said(words) => match words.iter().find(|w| !said(answer, w)) {
                Some(w) => Err(format!("the answer {answer:?} does not say {w:?}")),
                None => Ok(()),
            },
            Self::Setting {
                schema,
                key,
                values,
            } => {
                let got = env.gsettings(&["get", schema, key])?;
                if values.contains(&got.as_str()) {
                    Ok(())
                } else {
                    Err(format!(
                        "{schema} {key} is {got}, wanted {}",
                        values.join(" or ")
                    ))
                }
            }
        }
    }
}

pub fn judge(task: &AppTask, env: &Env, answer: &str) -> Result<(), String> {
    let wrong: Vec<_> = task
        .want
        .iter()
        .filter_map(|w| w.check(task, env, answer).err())
        .collect();
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(wrong.join("; "))
    }
}

fn first(word: &str) -> &str {
    word.split('|').next().unwrap_or(word)
}

/// What a person who did the task right leaves behind, made directly; returns the answer to report.
pub fn solve(task: &AppTask, env: &Env) -> Result<String, String> {
    let mut said: Vec<&str> = vec![];
    for want in task.want {
        let io = |e: io::Error| e.to_string();
        let want = match want {
            Want::Any(wants) => &wants[0],
            want => want,
        };
        match *want {
            Want::Any(_) => unreachable!("not nested"),
            Want::Has { path, words } => write(&env.at(path), &words.join("\n")).map_err(io)?,
            Want::Lines { path, lines } => write(&env.at(path), &lines.join("\n")).map_err(io)?,
            Want::Same { path, from } => write(&env.at(path), task.fixture(from)).map_err(io)?,
            Want::Gone(path) if env.at(path).is_dir() => {
                std::fs::remove_dir_all(env.at(path)).map_err(io)?
            }
            Want::Gone(path) => std::fs::remove_file(env.at(path)).map_err(io)?,
            Want::Dir(path) => std::fs::create_dir_all(env.at(path)).map_err(io)?,
            Want::Said(words) => said.extend(words.iter().map(|w| first(w))),
            Want::Rows { path, rows } => {
                let line =
                    |row: &&[&str]| row.iter().map(|w| first(w)).collect::<Vec<_>>().join(",");
                let text: Vec<_> = rows.iter().map(line).collect();
                write(&env.at(path), &text.join("\n")).map_err(io)?
            }
            Want::Setting {
                schema,
                key,
                values,
            } => {
                env.gsettings(&["set", schema, key, values[0]])?;
            }
        }
    }
    Ok(said.join(" "))
}

/// The fake engine: leaves the outcome of the reference solution and reports it, whatever it is asked.
/// It proves the session, the checks and the scoring; it never touches an app.
pub struct Reference {
    task: &'static AppTask,
    scripted: bool,
    finished: bool,
}

impl Reference {
    pub fn new(task: &'static AppTask) -> Self {
        Self {
            task,
            scripted: false,
            finished: false,
        }
    }
}

impl Engine for Reference {
    async fn turn(&mut self, _: &'static [ToolSpec], _: Input) -> io::Result<Vec<RawCall>> {
        if self.finished {
            return Ok(vec![]);
        }
        let env = Env::from_session()?;
        let code = script(self.task, &env);
        if let Some(code) = &code
            && !std::mem::replace(&mut self.scripted, true)
        {
            return Ok(vec![RawCall {
                id: "s1".into(),
                name: "script".into(),
                args: json!({"code": code}).to_string(),
            }]);
        }
        self.finished = true;
        // A scripted task is judged on what its script left.
        let answer = match code {
            Some(_) => String::new(),
            None => solve(self.task, &env).map_err(io::Error::other)?,
        };
        let summary = if answer.is_empty() {
            "Done.".into()
        } else {
            answer
        };
        let done = json!({"summary": summary, "success": true}).to_string();
        Ok(vec![RawCall {
            id: "c1".into(),
            name: "done".into(),
            args: done,
        }])
    }
}

/// Run one task in this session (its HOME and X server), with `drive`.
pub async fn run_session(task: &'static AppTask, drive: impl Drive, options: &Options) -> Row {
    let began = Instant::now();
    let replies = Replies::default();
    let row = |result, ended| Row {
        task: task.id,
        category: task.category,
        result,
        ended,
        seconds: began.elapsed().as_secs_f32(),
        replies: std::mem::take(&mut *replies.lock().unwrap()),
    };
    if let Err(e) = super::wm::start() {
        return row(Status::Skipped(format!("no X server: {e}")), String::new());
    }
    let env = match Env::from_session().and_then(|e| prepare(task, &e).map(|()| e)) {
        Ok(env) => env,
        Err(e) => {
            return row(
                Status::Skipped(format!("session not ready: {e}")),
                String::new(),
            );
        }
    };
    // The agent cannot guess the throwaway home from "the Documents folder", and a guess would be a real path.
    let request = format!(
        "{} (Your home folder is {}.)",
        task.request,
        env.home.display()
    )
    .replace("{home}", &env.home.display().to_string());
    let approvals = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let outcome = match on_x11(drive, &request, options, approvals.clone(), &replies).await {
        Ok(outcome) => outcome,
        Err(why) => return row(Status::Skipped(why), String::new()),
    };
    // An app may still be writing its file.
    std::thread::sleep(Duration::from_millis(500));
    let answer = match &outcome {
        Ok(Outcome::Done { summary: text, .. } | Outcome::Said(text) | Outcome::Partial(text)) => {
            text
        }
        _ => "",
    };
    let asked = approvals.load(std::sync::atomic::Ordering::SeqCst);
    let ended = match asked {
        0 => ended(&outcome),
        n => format!("{}; {n} approvals granted", ended(&outcome)),
    };
    row(finish(judge(task, &env, answer), &outcome), ended)
}

#[cfg(test)]
mod tests;
