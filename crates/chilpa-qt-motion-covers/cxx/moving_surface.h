#pragma once
#include <QtGui/QImage>
#include <QtQuick/QQuickItem>
#include <QtQuick/QSGTextureProvider>

// The frame a moving cover is at, as a texture for the shader that rounds
// every cover. It draws nothing itself and holds one frame, not the others.
class MovingSurface : public QQuickItem {
    Q_OBJECT
    // Whether there is a frame to draw.
    Q_PROPERTY(bool filled READ filled NOTIFY filledChanged)
public:
    explicit MovingSurface(QQuickItem *parent = nullptr);
    ~MovingSurface() override;
    bool filled() const { return m_filled; }
    // A null image lets go of the frame.
    Q_INVOKABLE void show(const QImage &frame);
    Q_INVOKABLE void clear() { show(QImage()); }
    bool isTextureProvider() const override { return true; }
    QSGTextureProvider *textureProvider() const override;
signals:
    void filledChanged();
    // The frame went to the renderer.
    void drawn();
public slots:
    // Found by name by the window when its scene graph goes away.
    void invalidateSceneGraph();
protected:
    QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *) override;
    void releaseResources() override;
private:
    class Provider;
    QImage m_frame;
    bool m_filled = false;
    bool m_fresh = false;
    mutable Provider *m_provider = nullptr;
};

extern "C" void chilpa_moving_surface_register_qml_type();
