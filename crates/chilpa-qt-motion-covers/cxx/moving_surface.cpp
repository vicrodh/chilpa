#include "moving_surface.h"
#include "film_surface.h"
#include <QtCore/QCoreApplication>
#include <QtCore/QRunnable>
#include <QtQml/qqml.h>
#include <QtQuick/QQuickWindow>
#include <QtQuick/QSGTexture>
#include <memory>

// Lives in the renderer's thread, as the texture does.
class MovingSurface::Provider : public QSGTextureProvider {
public:
    QSGTexture *texture() const override { return m_texture.get(); }
    void set(QSGTexture *texture) {
        m_texture.reset(texture);
        if (texture) {
            texture->setFiltering(QSGTexture::Linear);
            texture->setHorizontalWrapMode(QSGTexture::ClampToEdge);
            texture->setVerticalWrapMode(QSGTexture::ClampToEdge);
        }
        emit textureChanged();
    }
private:
    std::unique_ptr<QSGTexture> m_texture;
};

namespace {
// The provider goes where its texture may be let go of.
class Letting : public QRunnable {
public:
    explicit Letting(QObject *what) : m_what(what) {}
    ~Letting() override { delete m_what; }
    void run() override { delete std::exchange(m_what, nullptr); }
private:
    QObject *m_what;
};
}

MovingSurface::MovingSurface(QQuickItem *parent) : QQuickItem(parent) {
    setFlag(ItemHasContents, true);
}

// The window calls releaseResources before this when it had one.
MovingSurface::~MovingSurface() = default;

void MovingSurface::show(const QImage &frame) {
    m_frame = frame;
    m_fresh = true;
    update();
    if (m_filled == frame.isNull()) {
        m_filled = !frame.isNull();
        emit filledChanged();
    }
}

QSGTextureProvider *MovingSurface::textureProvider() const {
    if (!m_provider) m_provider = new Provider;
    return m_provider;
}

QSGNode *MovingSurface::updatePaintNode(QSGNode *old, UpdatePaintNodeData *) {
    if (m_fresh) {
        m_fresh = false;
        static_cast<Provider *>(textureProvider())->set(m_frame.isNull() ? nullptr : window()->createTextureFromImage(m_frame));
        QMetaObject::invokeMethod(this, &MovingSurface::drawn, Qt::QueuedConnection);
    }
    return old;
}

void MovingSurface::invalidateSceneGraph() {
    delete std::exchange(m_provider, nullptr);
    m_fresh = m_filled;
}

void MovingSurface::releaseResources() {
    if (!m_provider) return;
    window()->scheduleRenderJob(new Letting(std::exchange(m_provider, nullptr)), QQuickWindow::BeforeSynchronizingStage);
    m_fresh = m_filled;
}

extern "C" void chilpa_moving_surface_register_qml_type() {
    static bool registered = false;
    if (registered) return;
    registered = true;
    qmlRegisterType<MovingSurface>("app.chilpa.motion.covers", 1, 0, "MovingSurface");
    // Named here, or the linker leaves the other one out: the window's crate
    // asks only for this.
    chilpa_film_surface_register_qml_types();
}

Q_COREAPP_STARTUP_FUNCTION(chilpa_moving_surface_register_qml_type)
