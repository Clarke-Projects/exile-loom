#include <KWayland/Client/fakeinput.h>
#include <KWayland/Client/registry.h>
#include <QCoreApplication>
#include <QPointF>
#include <QSizeF>
#include <QThread>
#include <QString>
#include <wayland-client.h>
#include <linux/input-event-codes.h>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <string>
int main(int argc, char **argv) {
    QCoreApplication app(argc, argv);
    const char *role = std::getenv("EXILE_ISOLATED_CANVAS_QA");
    const char *display = std::getenv("WAYLAND_DISPLAY");
    const char *runtime = std::getenv("XDG_RUNTIME_DIR");
    if (!role || std::strcmp(role, "yes") || !display || std::strcmp(display, "excanvas") ||
        !runtime || std::strncmp(runtime, "/tmp/excanvas.", 14) ||
        std::getenv("WAYLAND_SOCKET"))
        return 2;
    std::unique_ptr<wl_display, decltype(&wl_display_disconnect)> d(wl_display_connect(nullptr), wl_display_disconnect);
    if (!d) return 3;
    using namespace KWayland::Client;
    Registry registry;
    registry.create(d.get());
    registry.setup();
    if (wl_display_roundtrip(d.get()) < 0 || !registry.hasInterface(Registry::Interface::FakeInput)) return 4;
    auto entry = registry.interface(Registry::Interface::FakeInput);
    std::unique_ptr<FakeInput> fake(registry.createFakeInput(entry.name, entry.version));
    if (!fake || !fake->isValid()) return 5;
    fake->authenticate(QStringLiteral("Exile Loom private canvas QA"), QStringLiteral("Disposable virtual compositor keyboard and pointer regression"));
    if (wl_display_roundtrip(d.get()) < 0) return 6;
    if (argc == 4 && std::strcmp(argv[1], "click") == 0) {
        QThread::msleep(200);
        fake->requestPointerMoveAbsolute(QPointF(std::stod(argv[2]), std::stod(argv[3])));
        fake->requestPointerMove(QSizeF(1,1));
        wl_display_roundtrip(d.get());
        QThread::msleep(100);
        fake->requestPointerButtonPress(BTN_LEFT);
        wl_display_roundtrip(d.get());
        QThread::msleep(100);
        fake->requestPointerButtonRelease(BTN_LEFT);
        wl_display_roundtrip(d.get());
        QThread::msleep(100);
    } else if (argc == 3 && std::strcmp(argv[1], "key") == 0) {
        const auto key = static_cast<quint32>(std::stoul(argv[2]));
        fake->requestKeyboardKeyPress(key);
        wl_display_roundtrip(d.get());
        fake->requestKeyboardKeyRelease(key);
    } else {
        return 7;
    }
    return wl_display_roundtrip(d.get()) < 0 ? 8 : 0;
}
