//! Reference measurements from the v0.3.0 release on three display geometries.
use anyhow::Result;
use groundrise::core::{actions::*, geometry::*, layout::Canvas, sight::*};

fn rect(v: &[f64]) -> Rect {
    Rect::new(v[0], v[1], v[2], v[3])
}
#[test]
fn layout_matches_reference() -> Result<()> {
    let rows: Vec<Vec<Vec<f64>>> = serde_json::from_str(include_str!("data/layout-0.3.json"))?;
    assert_eq!(rows.len(), 27);
    for v in &rows {
        let (screen, source, obstacle) = (rect(&v[0]), rect(&v[1]), rect(&v[2]));
        let out = Canvas {
            screen,
            avoid: &[source, obstacle],
            words: &[],
            window: None,
        }
        .place(source, 213., 58.);
        assert_eq!(out.card, rect(&v[3]));
        for (a, b) in [
            (out.target.center(), rect(&v[4]).center()),
            (out.start, Point::new(v[5][0], v[5][1])),
            (out.tip, Point::new(v[6][0], v[6][1])),
            (out.bend, Point::new(v[7][0], v[7][1])),
        ] {
            assert!(a.distance(b) < 0.0001, "{a:?} vs {b:?}");
        }
        assert!(screen.includes(out.card));
        assert!(out.target.intersect(out.card).is_none());
    }
    Ok(())
}

#[test]
fn coordinates() {
    let a = Rect::new(-1200., -30., 1200., 720.);
    assert_eq!(a.locate(500, 500), Some(a.center()));
    assert_eq!(a.relative(a.center()), (500, 500));
    assert!(a.locate(1000, 1000).is_some_and(|v| a.contains(v)));
    assert_eq!(a.locate(1001, 0), None);
    assert_eq!(a.flip(900.).flip(900.), a);
}
#[test]
fn text_targeting() {
    let words = vec![
        Hit::new(
            "Example project: edit the timeline for multiple clips",
            Rect::new(180., 253., 816., 36.),
        ),
        Hit::new("Example project…", Rect::new(190., 52., 160., 20.)),
        Hit::new("Open", Rect::new(190., 340., 70., 20.)),
        Hit::new("Open", Rect::new(190., 435., 70., 20.)),
    ];
    assert_eq!(
        visible_text("Example project： edit the timeline", &words, None),
        words.first()
    );
    assert_eq!(
        visible_text(
            "Example project: edit the timeline for multiple clips #8",
            &words,
            None
        ),
        words.first()
    );
    assert_eq!(visible_text("Open", &words, None), None);
    assert_eq!(
        visible_text("Open", &words, Some(words[3].rect.center())),
        words.get(3)
    );
    assert_eq!(
        visible_text("unknown icon", &words, Some(words[1].rect.center())),
        None
    );
    assert!(landmarks(Rect::new(156., 42., 1090., 680.), &words).contains("edit the timeline"));
}
#[test]
fn shortcuts_and_private_fields() -> Result<()> {
    assert_eq!(KeyChord::parse("⌘⇧S")?, KeyChord::parse("cmd+shift+s")?);
    assert_eq!(KeyChord::parse("回车键")?.code, 36);
    assert_eq!(KeyChord::parse("cmd+,")?.code, 43);
    assert_eq!(KeyChord::parse("ctrl++")?, KeyChord::parse("ctrl+shift+=")?);
    assert!(KeyChord::parse("cmd+fake").is_err());
    assert!(protected("AXTextField", "AXSecureTextField", &[]));
    assert!(protected("AXTextField", "", &["短信验证码".into()]));
    assert!(!protected("AXTextField", "", &["搜索".into()]));
    Ok(())
}
#[test]
fn tool_surface() {
    assert!(Operation::decode("mouse", r#"{"action":"click","text":"open"}"#).is_ok());
    assert!(Operation::decode("keyboard", r#"{"action":"click","text":"open"}"#).is_err());
    assert!(Operation::decode("mouse", r#"{"action":"click","text":"", "x":1001,"y":2}"#).is_err());
    assert!(Operation::decode("keyboard", r#"{"action":"type","text":"中文"}"#).is_ok());
    assert!(
        Operation::decode(
            "mouse",
            r#"{"action":"drag","x":0,"y":1,"endX":790,"endY":811}"#
        )
        .is_ok()
    );
    assert!(Operation::decode("open_app", "{}").is_err());
    assert!(Operation::decode("screen_guide", r#"{"items":[],"replace":true}"#).is_ok());
    assert!(Operation::decode("screen_guide",r#"{"items":[{"shape":"click","target":"text","caption":"click","x":53,"y":11}],"replace":true}"#).is_err());
}
#[test]
fn arrow_avoids_adjacent_button() {
    let next = Rect::new(582., 247., 72., 32.);
    let favorite = Rect::new(663., 247., 86., 32.);
    let words = [next, favorite];
    let guide = Canvas {
        screen: Rect::new(0., 0., 1344., 832.),
        avoid: &[Rect::new(263., 8., 516., 329.), next, favorite],
        words: &words,
        window: None,
    }
    .place(next, 176., 63.);
    assert!(!favorite.expand(9., 9.).contains(guide.tip));
    assert!(!next.contains(guide.tip));
    for n in 0..=40 {
        let point = guide.path_point(f64::from(n) / 40.);
        assert!(!favorite.contains(point));
        assert!(!next.contains(point));
    }
}
#[test]
fn guides_on_a_scaled_desktop() -> Result<()> {
    use groundrise::core::{
        frame::Album,
        overlay::{Ink, Stage},
    };
    let guide = Guide {
        completes_request: true,
        replace: true,
        items: [
            ("下一张", "切换到下一张照片"),
            ("收藏", "把这张照片加入收藏"),
        ]
        .map(|(target, caption)| Mark {
            shape: Shape::Arrow,
            target: target.into(),
            caption: caption.into(),
            x: None,
            y: None,
        })
        .to_vec(),
    };
    for zoom in [1., 1.25, 1.5, 1.75, 2.] {
        let screen = Rect::new(0., 0., 1344. / zoom, 832. / zoom);
        let area = Rect::new(screen.w / 2. - 241., 113., 482., 168.);
        let frame = Album::default().observe(area, 1, 960)?;
        let panel = Rect::new(screen.w / 2. - 258., 8., 516., 329.);
        let mut ink = Ink::default();
        ink.apply(
            &guide,
            &frame,
            Stage {
                panel,
                display: screen,
                practice: true,
                ..Stage::default()
            },
        )?;
        assert_eq!(ink.cards.len(), 2);
        let previous = area.shift(94., -8.);
        ink.reposition(
            area,
            previous,
            &Album::default().hits(previous),
            Stage {
                panel: panel.shift(94., -8.),
                display: screen,
                practice: true,
                ..Stage::default()
            },
        );
        ink.reposition(
            previous,
            area,
            &frame.hits,
            Stage {
                panel,
                display: screen,
                practice: true,
                ..Stage::default()
            },
        );
        let a = ink.cards[0].layout;
        let b = ink.cards[1].layout;
        assert!(a.card.intersect(b.card).is_none());
        for l in [a, b] {
            assert!(screen.includes(l.card));
            assert!(
                frame
                    .hits
                    .iter()
                    .all(|w| w.rect.intersect(l.card).is_none())
            );
        }
        let points = |l: groundrise::core::layout::Layout| {
            (0..=50)
                .map(|i| l.path_point(f64::from(i) / 50.))
                .collect::<Vec<_>>()
        };
        let path = points(a);
        let distance = points(b)
            .iter()
            .flat_map(|v| path.iter().map(move |q| q.distance(*v)))
            .fold(f64::INFINITY, f64::min);
        assert!(distance > 3., "{zoom}x spacing {distance} {a:?} {b:?}");
    }
    Ok(())
}
