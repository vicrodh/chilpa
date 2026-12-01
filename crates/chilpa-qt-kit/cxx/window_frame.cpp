// The frame of the main window on Windows. The hit test is ported from QBZ
// (crates/qbz-qt/cxx/win_shell.cpp, QbzNcHitTestFilter).
//
// Snap, Win+Arrow and dragging to an edge key on WS_THICKFRAME, which
// Qt.FramelessWindowHint removes, so on Windows the window asks for an
// expanded client area with Qt.CustomizeWindowHint instead (Main.qml).
//
// Qt 6.11 expands the client area over the caption only: its WM_NCCALCSIZE
// keeps the resize border on the left, right and bottom
// (qwindowswindow.cpp:1183-1197), and a window with WS_THICKFRAME and no
// WS_CAPTION gets that border painted the classic way, a light line inside
// the system's own edge on three sides. This filter answers WM_NCCALCSIZE
// with the whole window as client area, so there is no frame left to paint,
// and keeps a maximized window inside the screen by taking the border off
// every side, as Qt does for the top.
//
// With no frame, DefWindowProcW answers HTCLIENT everywhere, and with the
// hint Qt answers HTNOWHERE (measured in QBZ), where Windows sends no mouse
// input. So the filter answers WM_NCHITTEST itself: the eight edges within
// the resize border, HTCLIENT inside. Dragging stays with QML's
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
#include <windowsx.h>
#pragma comment(lib, "user32.lib")

namespace {

// The resize border Windows gives a sizable window at the window's DPI.
int resizeBorder(HWND hwnd)
{
    const UINT dpi = GetDpiForWindow(hwnd);
    return GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
}

bool fullScreen(HWND hwnd)
{
    RECT window{};
    GetWindowRect(hwnd, &window);
    MONITORINFO monitor{};
    monitor.cbSize = sizeof(monitor);
    GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &monitor);
    return EqualRect(&window, &monitor.rcMonitor);
}

LRESULT hitTest(HWND hwnd, LPARAM lParam)
{
    if (IsZoomed(hwnd) || fullScreen(hwnd))
        return HTCLIENT;
    RECT window{};
    GetWindowRect(hwnd, &window);
    const int x = GET_X_LPARAM(lParam);
    const int y = GET_Y_LPARAM(lParam);
    const int border = resizeBorder(hwnd);
    const bool left = x < window.left + border;
    const bool right = x >= window.right - border;
    const bool top = y < window.top + border;
    const bool bottom = y >= window.bottom - border;
    if (top && left)
        return HTTOPLEFT;
    if (top && right)
        return HTTOPRIGHT;
    if (bottom && left)
        return HTBOTTOMLEFT;
    if (bottom && right)
        return HTBOTTOMRIGHT;
    if (left)
        return HTLEFT;
    if (right)
        return HTRIGHT;
    if (top)
        return HTTOP;
    if (bottom)
        return HTBOTTOM;
    return HTCLIENT;
}

class FrameFilter : public QAbstractNativeEventFilter
{
public:
    bool nativeEventFilter(const QByteArray &type, void *message, qintptr *result) override
    {
        if (type != QByteArrayLiteral("windows_generic_MSG"))
            return false;
        MSG *msg = static_cast<MSG *>(message);
        if (!msg || (msg->message != WM_NCHITTEST && msg->message != WM_NCCALCSIZE))
            return false;
        // Only a sizable window without a caption: menus, tooltips and popups
        // have no WS_THICKFRAME, and a window with the system title bar keeps
        // Qt's own frame.
        const LONG_PTR style = GetWindowLongPtrW(msg->hwnd, GWL_STYLE);
        if ((style & WS_THICKFRAME) == 0 || (style & WS_CAPTION) == WS_CAPTION)
            return false;
        if (msg->message == WM_NCHITTEST) {
            *result = static_cast<qintptr>(hitTest(msg->hwnd, msg->lParam));
            return true;
        }
        // WM_NCCALCSIZE: the first rectangle comes in as the window and goes
        // out as the client area. Untouched, they are the same.
        if (!msg->wParam)
            return false;
        auto *params = reinterpret_cast<NCCALCSIZE_PARAMS *>(msg->lParam);
        if (IsZoomed(msg->hwnd) && !fullScreen(msg->hwnd)) {
            const int border = resizeBorder(msg->hwnd);
            InflateRect(&params->rgrc[0], -border, -border);
        }
        *result = 0;
        return true;
    }
};

} // namespace
#endif

extern "C" void chilpa_install_window_frame()
{
#ifdef _WIN32
    static FrameFilter *filter = nullptr;
    if (filter)
        return;
    filter = new FrameFilter;
    QCoreApplication::instance()->installNativeEventFilter(filter);
#endif
}
