#pragma once
#include <QtCore/QList>
#include <QtCore/QPointer>
#include <QtQuick/QQuickItem>
#include <QtQuick/QSGTextureProvider>
#include <memory>

// The picture a video is at, as two textures for a shader: its light, which
// this is, and its color, which FilmTint is. The pictures are already in the
// card's memory: they are taken as they are, and none is copied. It draws
// nothing itself.
class FilmSurface : public QQuickItem {
    Q_OBJECT
    // Whether there is a picture to draw.
    Q_PROPERTY(bool filled READ filled NOTIFY filledChanged)
    // The card that draws the window, once known. Empty while it is not, and
    // where a picture cannot be taken from the card's memory.
    Q_PROPERTY(QString card READ card NOTIFY cardChanged)
    // Whether anybody can see the window, as the compositor tells it.
    Q_PROPERTY(bool exposed READ exposed NOTIFY exposedChanged)
public:
    class Provider;
    explicit FilmSurface(QQuickItem *parent = nullptr);
    ~FilmSurface() override;
    bool filled() const { return m_filled; }
    QString card() const { return m_card; }
    bool exposed() const { return m_exposed; }
    bool eventFilter(QObject *of, QEvent *event) override;
    // `memory` stays the caller's. The shape is the width, the height, the
    // two halves of the modifier, the two offsets and the two pitches.
    Q_INVOKABLE void show(int memory, const QList<qint32> &shape);
    Q_INVOKABLE void clear();
    bool isTextureProvider() const override { return true; }
    QSGTextureProvider *textureProvider() const override;
    QSGTextureProvider *tint() const;
signals:
    void filledChanged();
    void cardChanged();
    void exposedChanged();
    // The picture went to the renderer.
    void drawn();
    // The renderer could not take it.
    void refused();
public slots:
    // Found by name by the window when its scene graph goes away.
    void invalidateSceneGraph();
protected:
    QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *) override;
    void releaseResources() override;
    void itemChange(ItemChange change, const ItemChangeData &value) override;
private:
    void look(const QWindow *at);
    void setFilled(bool filled);
    void learn(const QString &card);
    struct Waiting;
    std::unique_ptr<Waiting> m_waiting;
    QString m_card;
    QPointer<QQuickWindow> m_watched;
    bool m_exposed = false;
    bool m_filled = false;
    bool m_empty = false;
    bool m_asked = false;
    mutable Provider *m_light = nullptr;
    mutable Provider *m_tint = nullptr;
};

// The color of the picture `of` is at.
class FilmTint : public QQuickItem {
    Q_OBJECT
    Q_PROPERTY(FilmSurface *of MEMBER m_of NOTIFY ofChanged)
public:
    explicit FilmTint(QQuickItem *parent = nullptr) : QQuickItem(parent) {}
    bool isTextureProvider() const override { return true; }
    QSGTextureProvider *textureProvider() const override { return m_of ? m_of->tint() : nullptr; }
signals:
    void ofChanged();
private:
    QPointer<FilmSurface> m_of;
};

extern "C" void chilpa_film_surface_register_qml_types();
