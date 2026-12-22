// Throwaway window for tests/set.rs: every change the app itself sees is printed.
#include <QtWidgets>
#include <cstdio>

static void say(const char *key, const QString &value) {
    std::printf("%s %s\n", key, qPrintable(value));
    std::fflush(stdout);
}

int main(int argc, char **argv) {
    QApplication app(argc, argv);
    QWidget window;
    window.setWindowTitle("set-qt");
    window.resize(500, 700);
    auto *box = new QVBoxLayout(&window);
    auto named = [&](QWidget *widget, const char *name) {
        widget->setAccessibleName(name);
        box->addWidget(widget);
    };
    auto *name = new QLineEdit("old");
    named(name, "Name");
    auto *readonly = new QLineEdit("fixed");
    readonly->setReadOnly(true);
    named(readonly, "Readonly");
    auto *secret = new QLineEdit;
    secret->setEchoMode(QLineEdit::Password);
    named(secret, "Secret");
    auto *volume = new QSlider(Qt::Horizontal);
    volume->setRange(0, 100);
    named(volume, "Volume");
    auto *count = new QSpinBox;
    count->setRange(1, 10);
    named(count, "Count");
    auto *color = new QComboBox;
    color->addItems({"Red", "Green", "Blue"});
    named(color, "Color");
    auto *tabs = new QTabWidget;
    tabs->addTab(new QLabel("First body"), "First");
    tabs->addTab(new QLabel("Second body"), "Second");
    named(tabs, "Tabs");
    auto *list = new QListWidget;
    for (int i = 0; i < 60; i++) list->addItem(QString("item %1").arg(i));
    list->setMaximumHeight(120);
    named(list, "List");

    QObject::connect(name, &QLineEdit::textChanged, [](const QString &t) {
        say("Name", t);
        // Units past a NUL would not print.
        say("NameLength", QString::number(t.size()));
    });
    QObject::connect(readonly, &QLineEdit::textChanged, [](const QString &t) { say("Readonly", t); });
    QObject::connect(secret, &QLineEdit::textChanged, [] { say("Secret", "written"); });
    QObject::connect(volume, &QSlider::valueChanged, [](int v) { say("Volume", QString::number(v)); });
    QObject::connect(count, &QSpinBox::valueChanged, [](int v) { say("Count", QString::number(v)); });
    QObject::connect(color, &QComboBox::currentTextChanged, [](const QString &t) { say("Color", t); });
    QObject::connect(tabs, &QTabWidget::currentChanged, [](int i) { say("Tab", QString::number(i)); });
    QObject::connect(list, &QListWidget::itemSelectionChanged, [list] {
        for (auto *item : list->selectedItems()) say("Row", QString::number(list->row(item)));
    });
    window.show();
    return app.exec();
}
