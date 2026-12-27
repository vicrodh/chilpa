#include "film_surface.h"
#include <QtCore/QCoreApplication>
#include <QtCore/QEvent>
#include <QtCore/QRunnable>
#include <QtQml/qqml.h>
#include <QtQuick/QQuickWindow>
#include <QtQuick/QSGRendererInterface>
#include <QtQuick/QSGTexture>
#include <utility>

#if defined(Q_OS_LINUX) && QT_CONFIG(opengl) && QT_CONFIG(egl)
#define CHILPA_FILMS 1
#include <QtGui/QOpenGLContext>
#include <QtGui/QOpenGLFunctions>
#include <QtQuick/qsgtexture_platform.h>
#include <fcntl.h>
#include <unistd.h>
#endif

// Lives in the renderer's thread, as the texture does.
class FilmSurface::Provider : public QSGTextureProvider {
public:
    ~Provider() override { set(nullptr, 0); }
    QSGTexture *texture() const override { return m_texture.get(); }
    void set(QSGTexture *texture, unsigned name) {
        m_texture.reset(texture);
#ifdef CHILPA_FILMS
        // Without a context its names are gone with it.
        if (m_name && QOpenGLContext::currentContext()) QOpenGLContext::currentContext()->functions()->glDeleteTextures(1, &m_name);
#endif
        m_name = name;
        if (texture) {
            texture->setFiltering(QSGTexture::Linear);
            texture->setHorizontalWrapMode(QSGTexture::ClampToEdge);
            texture->setVerticalWrapMode(QSGTexture::ClampToEdge);
        }
        emit textureChanged();
    }
private:
    std::unique_ptr<QSGTexture> m_texture;
    unsigned m_name = 0;
};

// A picture on its way to the renderer. It owns its descriptor.
struct FilmSurface::Waiting {
    int memory = -1;
    QList<qint32> shape;
    ~Waiting() {
#ifdef CHILPA_FILMS
        if (memory >= 0) ::close(memory);
#endif
    }
};

namespace {
// The providers go where their textures may be let go of.
class Letting : public QRunnable {
public:
    Letting(QObject *one, QObject *other) : m_one(one), m_other(other) {}
    ~Letting() override { run(); }
    void run() override {
        delete std::exchange(m_one, nullptr);
        delete std::exchange(m_other, nullptr);
    }
private:
    QObject *m_one;
    QObject *m_other;
};

#ifdef CHILPA_FILMS
// Only what is used of EGL, so that building needs none of its headers and
// the window links none of it: Qt hands over each function.
constexpr int Egl_None = 0x3038, Egl_Width = 0x3057, Egl_Height = 0x3056, Egl_Extensions = 0x3055, Egl_Dma_Buf = 0x3270, Egl_Fourcc = 0x3271,
              Egl_Memory = 0x3272, Egl_Offset = 0x3273, Egl_Pitch = 0x3274, Egl_Modifier_Low = 0x3443, Egl_Modifier_High = 0x3444,
              Egl_Device = 0x322C, Egl_Render_Node = 0x3377;
constexpr int One_Byte = 0x20203852;  // R8
constexpr int Two_Bytes = 0x38385247; // GR88

template <typename Function> Function found(const char *name) {
    return reinterpret_cast<Function>(QOpenGLContext::currentContext()->getProcAddress(name));
}

void *display() {
    auto *context = QOpenGLContext::currentContext();
    auto *egl = context ? context->nativeInterface<QNativeInterface::QEGLContext>() : nullptr;
    return egl ? egl->display() : nullptr;
}

// The node of the card behind the window; empty when it cannot take pictures.
QString node() {
    void *const from = display();
    if (!from) return {};
    const auto say = found<const char *(*)(void *, int)>("eglQueryString");
    const auto ask = found<unsigned (*)(void *, int, qintptr *)>("eglQueryDisplayAttribEXT");
    const auto name = found<const char *(*)(void *, int)>("eglQueryDeviceStringEXT");
    if (!say || !ask || !name) return {};
    const QList<QByteArray> known = QByteArray(say(from, Egl_Extensions)).split(' ');
    if (!known.contains("EGL_EXT_image_dma_buf_import_modifiers") || !found<void *>("glEGLImageTargetTexture2DOES")) return {};
    qintptr device = 0;
    if (!ask(from, Egl_Device, &device) || !device) return {};
    const char *path = name(reinterpret_cast<void *>(device), Egl_Render_Node);
    return path ? QString::fromLocal8Bit(path) : QString();
}

// One plane as a texture, or 0.
unsigned plane(int memory, int format, int width, int height, qint32 offset, qint32 pitch, qint32 high, qint32 low) {
    void *const on = display();
    static const auto make = found<void *(*)(void *, void *, unsigned, void *, const int *)>("eglCreateImageKHR");
    static const auto end = found<unsigned (*)(void *, void *)>("eglDestroyImageKHR");
    static const auto bind = found<void (*)(unsigned, void *)>("glEGLImageTargetTexture2DOES");
    if (!on || !make || !end || !bind) return 0;
    const int about[] = {Egl_Width, width, Egl_Height, height, Egl_Fourcc, format, Egl_Memory, memory, Egl_Offset, offset, Egl_Pitch, pitch,
                         Egl_Modifier_Low, low, Egl_Modifier_High, high, Egl_None};
    void *const image = make(on, nullptr, Egl_Dma_Buf, nullptr, about);
    if (!image) return 0;
    auto *gl = QOpenGLContext::currentContext()->functions();
    unsigned name = 0;
    gl->glGenTextures(1, &name);
    gl->glBindTexture(GL_TEXTURE_2D, name);
    // What others left behind is not about this one. A lost context answers
    // with an error for ever.
    for (int i = 0; i < 8 && gl->glGetError() != GL_NO_ERROR; ++i) { }
    bind(GL_TEXTURE_2D, image);
    // A card may make the image and still not take it as a plain texture.
    const bool taken = gl->glGetError() == GL_NO_ERROR;
    gl->glBindTexture(GL_TEXTURE_2D, 0);
    // The texture keeps the memory: neither the image nor the descriptor is
    // needed any more.
    end(on, image);
    if (taken) return name;
    gl->glDeleteTextures(1, &name);
    return 0;
}
#endif
}

FilmSurface::FilmSurface(QQuickItem *parent) : QQuickItem(parent) {
    setFlag(ItemHasContents, true);
}

// The window calls releaseResources before this when it had one.
FilmSurface::~FilmSurface() = default;

void FilmSurface::setFilled(bool filled) {
    if (m_filled == filled) return;
    m_filled = filled;
    emit filledChanged();
}

void FilmSurface::look(const QWindow *at) {
    const bool exposed = at && at->isExposed();
    if (m_exposed == exposed) return;
    m_exposed = exposed;
    emit exposedChanged();
}

// The window has no signal for it, only the event.
bool FilmSurface::eventFilter(QObject *of, QEvent *event) {
    if (of == m_watched && event->type() == QEvent::Expose) look(m_watched);
    return QQuickItem::eventFilter(of, event);
}

void FilmSurface::itemChange(ItemChange change, const ItemChangeData &value) {
    if (change == ItemSceneChange) {
        if (m_watched) m_watched->removeEventFilter(this);
        m_watched = value.window;
        if (m_watched) m_watched->installEventFilter(this);
        look(m_watched);
    }
    QQuickItem::itemChange(change, value);
}

void FilmSurface::show(int memory, const QList<qint32> &shape) {
#ifdef CHILPA_FILMS
    if (shape.size() != 8) return;
    auto waiting = std::make_unique<Waiting>();
    waiting->memory = ::fcntl(memory, F_DUPFD_CLOEXEC, 3);
    if (waiting->memory < 0) { emit refused(); return; }
    waiting->shape = shape;
    m_waiting = std::move(waiting);
    m_empty = false;
    update();
#else
    Q_UNUSED(memory) Q_UNUSED(shape)
#endif
}

void FilmSurface::clear() {
    m_waiting.reset();
    m_empty = true;
    update();
    setFilled(false);
}

QSGTextureProvider *FilmSurface::textureProvider() const {
    if (!m_light) m_light = new Provider;
    return m_light;
}

QSGTextureProvider *FilmSurface::tint() const {
    if (!m_tint) m_tint = new Provider;
    return m_tint;
}

void FilmSurface::learn(const QString &card) {
    if (m_card == card) return;
    m_card = card;
    emit cardChanged();
}

QSGNode *FilmSurface::updatePaintNode(QSGNode *old, UpdatePaintNodeData *) {
#ifdef CHILPA_FILMS
    const bool drawsWithGl = window()->rendererInterface()->graphicsApi() == QSGRendererInterface::OpenGL && QOpenGLContext::currentContext();
    if (!m_asked) {
        m_asked = true;
        QMetaObject::invokeMethod(this, [this, card = drawsWithGl ? node() : QString()] { learn(card); }, Qt::QueuedConnection);
    }
    auto *light = static_cast<Provider *>(textureProvider());
    auto *color = static_cast<Provider *>(tint());
    if (std::exchange(m_empty, false)) {
        light->set(nullptr, 0);
        color->set(nullptr, 0);
    }
    if (const auto waiting = std::exchange(m_waiting, nullptr)) {
        const auto &is = waiting->shape;
        const QSize seen(is[0], is[1]), half((is[0] + 1) / 2, (is[1] + 1) / 2);
        const unsigned bright = drawsWithGl ? plane(waiting->memory, One_Byte, seen.width(), seen.height(), is[4], is[6], is[2], is[3]) : 0;
        const unsigned tinted = bright ? plane(waiting->memory, Two_Bytes, half.width(), half.height(), is[5], is[7], is[2], is[3]) : 0;
        if (tinted) {
            light->set(QNativeInterface::QSGOpenGLTexture::fromNative(bright, window(), seen), bright);
            color->set(QNativeInterface::QSGOpenGLTexture::fromNative(tinted, window(), half), tinted);
            QMetaObject::invokeMethod(this, [this] { if (!m_empty) setFilled(true); emit drawn(); }, Qt::QueuedConnection);
        } else {
            if (bright) QOpenGLContext::currentContext()->functions()->glDeleteTextures(1, &bright);
            QMetaObject::invokeMethod(this, &FilmSurface::refused, Qt::QueuedConnection);
        }
    }
#endif
    return old;
}

void FilmSurface::invalidateSceneGraph() {
    delete std::exchange(m_light, nullptr);
    delete std::exchange(m_tint, nullptr);
    // What was shown is gone, and the next one may be drawn by another card.
    m_asked = false;
    QMetaObject::invokeMethod(this, [this] { setFilled(false); learn(QString()); update(); }, Qt::QueuedConnection);
}

void FilmSurface::releaseResources() {
    if (m_light || m_tint) window()->scheduleRenderJob(new Letting(std::exchange(m_light, nullptr), std::exchange(m_tint, nullptr)), QQuickWindow::BeforeSynchronizingStage);
    m_waiting.reset();
    m_asked = false;
}

extern "C" void chilpa_film_surface_register_qml_types() {
    static bool registered = false;
    if (registered) return;
    registered = true;
    qmlRegisterType<FilmSurface>("app.chilpa.motion.covers", 1, 0, "FilmSurface");
    qmlRegisterType<FilmTint>("app.chilpa.motion.covers", 1, 0, "FilmTint");
}

Q_COREAPP_STARTUP_FUNCTION(chilpa_film_surface_register_qml_types)
