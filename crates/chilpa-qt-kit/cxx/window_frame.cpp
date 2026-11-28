// The hit test of the main window on Windows. Ported from QBZ
// (crates/qbz-qt/cxx/win_shell.cpp, QbzNcHitTestFilter).
//
// Snap, Win+Arrow and dragging to an edge key on WS_THICKFRAME, which
// Qt.FramelessWindowHint removes, so on Windows the window asks for an
// expanded client area with Qt.CustomizeWindowHint instead (Main.qml). With
// that hint Qt answers WM_NCHITTEST with HTNOWHERE for every pixel, measured
// in QBZ, and Windows sends no mouse input there. This filter answers it as
// any sizable window without a caption: DefWindowProcW gives the eight edges
// near the frame and HTCLIENT everywhere else. Dragging stays with QML's
// startSystemMove().
//
// Elsewhere the function does nothing.

#ifdef _WIN32
#include <QtCore/QAbstractNativeEventFilter>
#include <QtCore/QByteArray>
#include <QtCore/QCoreApplication>
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#pragma comment(lib, "user32.lib")

namespace {

class HitTestFilter : public QAbstractNativeEventFilter
{
public:
    bool nativeEventFilter(const QByteArray &type, void *message, qintptr *result) override
    {
        if (type != QByteArrayLiteral("windows_generic_MSG"))
            return false;
        MSG *msg = static_cast<MSG *>(message);
        if (!msg || msg->message != WM_NCHITTEST)
            return false;
        // Only a sizable window without a caption: menus, tooltips and popups
        // have no WS_THICKFRAME, and a window with the system title bar keeps
        // Qt's own answer.
        const LONG_PTR style = GetWindowLongPtrW(msg->hwnd, GWL_STYLE);
        if ((style & WS_THICKFRAME) == 0 || (style & WS_CAPTION) == WS_CAPTION)
            return false;
        *result = static_cast<qintptr>(DefWindowProcW(msg->hwnd, WM_NCHITTEST, msg->wParam, msg->lParam));
        return true;
    }
};

} // namespace
#endif

extern "C" void chilpa_install_window_frame()
{
#ifdef _WIN32
    static HitTestFilter *filter = nullptr;
    if (filter)
        return;
    filter = new HitTestFilter;
    QCoreApplication::instance()->installNativeEventFilter(filter);
#endif
}
