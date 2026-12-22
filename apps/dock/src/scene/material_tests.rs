use super::*;

#[test]
fn popup_panels_keep_one_translucent_tint_in_each_palette() {
    for light in [false, true] {
        let standard = Theme::for_popup_look(Look {
            material: Material::Standard,
            light,
            glass: true,
            transparency: 50,
        });
        // Settings uses rgba(246,246,248,.55) / rgba(40,40,44,.5).
        let sidebar = if light {
            rgba(246, 246, 248, 140)
        } else {
            rgba(40, 40, 44, 128)
        };
        assert_eq!(standard.panel_tint, sidebar);
        for material in Material::ALL {
            let look = Look {
                material,
                light,
                glass: true,
                transparency: 50,
            };
            let owner = Theme::new(look);
            let popup = Theme::for_popup_look(look);
            assert_eq!(popup.panel_tint, owner.panel_tint);
            assert_eq!(popup.tint, owner.panel_tint);
            // The foreground coating leaves the native blur visible.
            assert!((112..=160).contains(&popup.panel_tint.A));
        }
    }
}

#[test]
fn bar_popups_preserve_explicit_materials_and_readable_solid_fallbacks() {
    for material in Material::ALL {
        for light in [false, true] {
            for glass in [false, true] {
                let look = Look {
                    material,
                    light,
                    glass,
                    transparency: 50,
                };
                let popup = Theme::for_popup_look(look);
                let expected = Theme::new(look);
                assert_eq!(popup.light, light);
                assert_eq!(popup.glass, glass);
                assert_eq!(popup.panel_tint, expected.panel_tint);
                assert_eq!(popup.rim, expected.rim);
                assert_eq!(popup.sheen, expected.sheen);
                assert_eq!(popup.lens, material == Material::LiquidGlass && glass);
                if !glass {
                    assert_eq!(popup.panel_tint.A, 255);
                }
            }
        }
    }
}

#[test]
fn group_tiles_use_the_dock_material_and_stay_opaque_without_transparency() {
    for material in Material::ALL {
        for light in [false, true] {
            for glass in [false, true] {
                let theme = Theme::new(Look {
                    material,
                    light,
                    glass,
                    transparency: 50,
                });
                let group = theme.group_style();
                assert_eq!(group.fill, theme.tint);
                assert_eq!(group.sheen.A, theme.sheen);
                assert_eq!(group.rim_top.A, theme.rim[0]);
                assert_eq!(group.fill.A == 255, !glass);
                assert_eq!(group.ink.R < 100, light);
            }
        }
    }
    let palette = |material| {
        Theme::new(Look {
            material,
            light: false,
            glass: true,
            transparency: 50,
        })
        .group_style()
    };
    assert_ne!(palette(Material::Frosted), palette(Material::Clear));
    assert_ne!(palette(Material::Frosted), palette(Material::LiquidGlass));
}

#[test]
#[ignore = "Offscreen compositor surfaces only; no desktop, input or settings changes"]
fn native_group_tiles_draw_themed_icons_loading_cells_and_overflow_at_each_scale() -> Result<()> {
    use windows::Win32::System::WinRT::{
        CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
        DispatcherQueueOptions,
    };
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })?
    };
    let gfx = Gfx::new()?;
    let icon = IconImage {
        width: 2,
        height: 2,
        bgra: [80, 130, 190, 255].repeat(4),
    };
    for material in Material::ALL {
        for light in [false, true] {
            for glass in [false, true] {
                let style = Theme::new(Look {
                    material,
                    light,
                    glass,
                    transparency: 50,
                })
                .group_style();
                for side in [32, 48, 96, 144] {
                    for (icons, count) in [
                        ([None; 4], 1),
                        ([Some(&icon); 4], 4),
                        ([Some(&icon); 4], 12),
                    ] {
                        let brush = gfx.group_brush(side, &icons, count, style)?;
                        assert!(brush.Surface().is_ok());
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn frosted_keeps_the_backdrop_visible_and_its_text_panels_denser() {
    for light in [false, true] {
        let look = Look {
            material: Material::Frosted,
            light,
            glass: true,
            transparency: 50,
        };
        let dock = Theme::new(look);
        let bar = Theme::for_bar(look);
        // The icon surface retains at least 40% of its backdrop. The text
        // strip can be denser, but must still retain at least a quarter.
        assert!(255 - u16::from(dock.tint.A) >= 102);
        assert!(255 - u16::from(bar.tint.A) >= 64);
        assert!(dock.panel_tint.A > dock.tint.A);
        assert_eq!(dock.light, light);
    }
    let light = Theme::new(Look {
        material: Material::Frosted,
        light: true,
        glass: true,
        transparency: 50,
    });
    let dark = Theme::new(Look {
        material: Material::Frosted,
        light: false,
        glass: true,
        transparency: 50,
    });
    assert!(light.tint.R > dark.tint.R && light.tint.G > dark.tint.G && light.tint.B > dark.tint.B);
}

#[test]
fn disabling_transparency_keeps_every_palette_opaque_including_clear() {
    for material in Material::ALL {
        for light in [false, true] {
            let look = Look {
                material,
                light,
                glass: false,
                transparency: 50,
            };
            let dock = Theme::new(look);
            let bar = Theme::for_bar(look);
            assert!(!dock.glass && !bar.glass);
            assert_eq!(dock.tint.A, 255);
            assert_eq!(dock.panel_tint.A, 255);
            assert_eq!(bar.tint.A, 255);
            assert!(!dock.lens && !bar.lens);
        }
    }
}

#[test]
#[ignore = "Native composition regression; no windows, wallpaper or system preference changes"]
fn glass_materials_build_bounded_backdrop_layers_only_when_windows_allows_them() -> Result<()> {
    use windows::{
        UI::Composition::{
            CompositionBackdropBrush, CompositionColorBrush, CompositionEffectBrush,
            CompositionLinearGradientBrush,
        },
        Win32::System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        },
    };
    // SAFETY: Only this thread's private dispatcher/compositor is created.
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })?
    };
    let gfx = Gfx::new()?;
    fn panel_brushes(root: &ContainerVisual, brushes: &mut Vec<CompositionBrush>) -> Result<()> {
        if let Ok(sprite) = root.cast::<SpriteVisual>() {
            brushes.push(sprite.Brush()?);
        }
        for child in root.Children()? {
            if let Ok(container) = child.cast::<ContainerVisual>() {
                panel_brushes(&container, brushes)?;
            }
        }
        Ok(())
    }
    for material in Material::ALL {
        for light in [false, true] {
            for glass in [false, true] {
                let look = Look {
                    material,
                    light,
                    glass,
                    transparency: 50,
                };
                for theme in [
                    Theme::new(look),
                    Theme::for_bar(look),
                    Theme::for_popup_look(look),
                ] {
                    let fills = theme.fills(&gfx)?;
                    // The dock and the bar see the backdrop through their
                    // vibrancy effect (see `Gfx::backdrop`); panels directly.
                    let backdrops = fills
                        .iter()
                        .filter(|brush| {
                            brush.cast::<CompositionBackdropBrush>().is_ok()
                                || brush.cast::<CompositionEffectBrush>().is_ok()
                        })
                        .count();
                    assert_eq!(backdrops, usize::from(glass));
                    let tint = fills[usize::from(glass)]
                        .cast::<CompositionColorBrush>()?
                        .Color()?;
                    assert_eq!(tint, theme.tint);
                    assert_eq!(tint.A == 255, !glass);
                    let lens = material == Material::LiquidGlass && glass;
                    assert_eq!(fills.len(), 1 + usize::from(glass) + usize::from(lens));
                    if lens {
                        let coating = fills[2].cast::<CompositionLinearGradientBrush>()?;
                        assert_eq!(
                            coating.ColorStops()?.Size()? as usize,
                            lens_coating(theme.light).len()
                        );
                        assert_eq!(coating.EndPoint()?, v2(0.0, 1.0));
                        for (edge, start, end) in [
                            (DockEdge::Left, v2(1.0, 0.0), v2(0.0, 0.0)),
                            (DockEdge::Right, v2(0.0, 0.0), v2(1.0, 0.0)),
                        ] {
                            let fills = theme.fills_on(&gfx, edge)?;
                            let coating = fills[2].cast::<CompositionLinearGradientBrush>()?;
                            assert_eq!((coating.StartPoint()?, coating.EndPoint()?), (start, end));
                        }
                    }
                    // Build the real clipped surface as well as its brushes. This
                    // catches unsupported compositor calls without touching the desktop.
                    let panel = theme.panel(&gfx, v2(320.0, 160.0), 20.0, 1.0)?;
                    assert_eq!(panel.Children()?.Count()?, 2);
                    let mut brushes = Vec::new();
                    panel_brushes(&panel, &mut brushes)?;
                    assert_eq!(
                        brushes
                            .iter()
                            .filter(|b| b.cast::<CompositionBackdropBrush>().is_ok())
                            .count(),
                        usize::from(glass),
                        "real panels must use the native backdrop directly"
                    );
                    let tints: Vec<_> = brushes
                        .iter()
                        .filter_map(|b| b.cast::<CompositionColorBrush>().ok())
                        .collect();
                    assert_eq!(tints.len(), 1, "do not compound translucent tints");
                    assert_eq!(tints[0].Color()?, theme.panel_tint);
                    assert_eq!(brushes.len(), usize::from(glass) + 1 + usize::from(lens));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn liquid_glass_has_a_quieter_centre_and_readable_panels_in_both_palettes() {
    for light in [false, true] {
        let look = Look {
            material: Material::LiquidGlass,
            light,
            glass: true,
            transparency: 50,
        };
        let liquid = Theme::new(look);
        let frosted = Theme::new(Look {
            material: Material::Frosted,
            ..look
        });
        assert!(liquid.tint.A < frosted.tint.A);
        assert!(liquid.rim[0] > frosted.rim[0]);
        assert!(liquid.panel_tint.A < frosted.panel_tint.A);
        assert!(liquid.lens && Theme::for_bar(look).lens);
        assert!(!frosted.lens);
    }
}

#[test]
fn the_end_button_shows_on_every_glass_and_answers_the_pointer() {
    for material in Material::ALL {
        for light in [false, true] {
            for glass in [false, true] {
                for transparency in [0, 50, 100] {
                    let look = Theme::new(Look {
                        material,
                        light,
                        glass,
                        transparency,
                    })
                    .button;
                    // Parted from the glass, and faint until it is pointed at.
                    assert!(look.seam.A >= 40 && look.lip.A > 0);
                    assert!(look.rest.A > 0 && look.rest.A <= 48);
                    assert!(look.hover.A >= 24);
                    // Pale solid glass is shaded: white would not show on it.
                    if light && (!glass || transparency < 75) {
                        assert_eq!(look.hover.R, 0);
                    }
                    // Held down it is darker than when pointed at.
                    assert_eq!(look.pressed.R, 0);
                    assert!(look.hover.R == 255 || look.pressed.A > look.hover.A);
                }
            }
        }
    }
}

#[test]
fn a_button_slid_off_while_held_comes_up_and_goes_back_down() {
    assert_eq!(ButtonState::new(false, false), ButtonState::Idle);
    assert_eq!(ButtonState::new(true, false), ButtonState::Hovered);
    assert_eq!(ButtonState::new(true, true), ButtonState::Pressed);
    assert_eq!(ButtonState::new(false, true), ButtonState::Idle);
}

#[test]
#[ignore = "Requires Windows desktop composition; creates no visible window"]
fn native_end_button_is_the_glass_end_on_every_edge_and_at_every_scale() -> Result<()> {
    use muelle_core::{
        layout::{Metrics, end_button_length, layout},
        magnify::{Magnifier, magnify},
    };
    use windows::Win32::System::WinRT::{
        CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
        DispatcherQueueOptions,
    };
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })?
    };
    let gfx = Gfx::new()?;
    for edge in [DockEdge::Bottom, DockEdge::Left, DockEdge::Right] {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let mut layout = layout(&[ItemKind::Icon; 3], &Metrics::DEFAULT.scaled(scale));
            let length = end_button_length(layout.height, layout.height * 0.5).round();
            layout.add_end_button(length);
            let contents = [SlotContent::default(); 3];
            let scene = Scene::build(
                &gfx,
                &SceneInput {
                    layout: &layout,
                    contents: &contents,
                    theme: Theme::new(Look {
                        material: Material::Frosted,
                        light: false,
                        glass: true,
                        transparency: 50,
                    }),
                    scale,
                    frame: DockFrame::new(edge, (40.0, 60.0), layout.height),
                    remove_label: None,
                },
            )?;
            let button = scene
                .button
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("no button"))?;
            for (amount, state) in [
                (0.0, ButtonState::Idle),
                (1.0, ButtonState::Hovered),
                (1.0, ButtonState::Pressed),
            ] {
                let magnified = magnify(
                    &layout,
                    layout.elastic_width,
                    amount,
                    &Magnifier {
                        range: 180.0 * scale,
                        max_scale: 1.5,
                    },
                );
                scene.apply(&Frame {
                    state: &magnified,
                    hovered: None,
                    lifts: &[0.0; 3],
                    drag: None,
                    target: None,
                    button: state,
                    slide: 0.0,
                    snap: amount == 0.0,
                })?;
                let glass = scene.outline.Size()?;
                let (offset, size) = (button.root.Offset()?, button.root.Size()?);
                // As deep as the glass, and ending where it ends.
                let (along, depth, across) = if edge.is_vertical() {
                    assert!((offset.Y + size.Y - glass.Y).abs() < 1e-2);
                    (size.Y, size.X, offset.X)
                } else {
                    assert!((offset.X + size.X - glass.X).abs() < 1e-2);
                    (size.X, size.Y, offset.Y)
                };
                assert!((along - length).abs() < 1e-2, "{edge:?} {scale}");
                assert!((depth - layout.height).abs() < 1e-2 && across.abs() < 1e-2);
                assert_eq!(button.shown.get(), Some(state));
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "Requires Windows desktop composition; creates no visible window"]
fn native_shadow_stays_under_the_docks_own_part_while_the_drawer_slides() -> Result<()> {
    use muelle_core::{
        layout::{Metrics, end_button_length, layout},
        magnify::{Magnifier, magnify},
    };
    use windows::Win32::System::WinRT::{
        CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
        DispatcherQueueOptions,
    };
    let _queue = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })?
    };
    let gfx = Gfx::new()?;
    let magnifier = Magnifier {
        range: 180.0,
        max_scale: 1.5,
    };
    for edge in [DockEdge::Bottom, DockEdge::Left, DockEdge::Right] {
        // Where the shadow and the glass are with the drawer this far out;
        // none at all for a dock without one.
        let placed = |open: Option<f32>| -> Result<_> {
            let mut dock = layout(&[ItemKind::Icon; 3], &Metrics::DEFAULT);
            if open.is_some() {
                dock.add_drawer(2, &Metrics::DEFAULT);
            }
            dock.add_end_button(end_button_length(dock.height, dock.height * 0.5).round());
            if let (Some(drawer), Some(open)) = (&mut dock.drawer, open) {
                drawer.open = open;
            }
            let contents = vec![SlotContent::default(); dock.slots.len()];
            let scene = Scene::build(
                &gfx,
                &SceneInput {
                    layout: &dock,
                    contents: &contents,
                    theme: Theme::new(Look {
                        material: Material::Frosted,
                        light: false,
                        glass: true,
                        transparency: 50,
                    }),
                    scale: 1.0,
                    frame: DockFrame::new(edge, (40.0, 60.0), dock.height),
                    remove_label: None,
                },
            )?;
            scene.apply(&Frame {
                state: &magnify(&dock, 0.0, 0.0, &magnifier),
                hovered: None,
                lifts: &vec![0.0; dock.slots.len()],
                drag: None,
                target: None,
                button: ButtonState::Idle,
                slide: 0.0,
                snap: false,
            })?;
            let (offset, size) = (scene.shadow.Offset()?, scene.shadow.Size()?);
            let glass = scene.outline.Size()?;
            Ok(([offset.X, offset.Y, size.X, size.Y], [glass.X, glass.Y]))
        };
        let (shadow, glass) = placed(None)?;
        assert_eq!(shadow[2..], glass, "{edge:?}");
        for open in [0.0, 0.4, 1.0] {
            let (now, _) = placed(Some(open))?;
            let moved = shadow.iter().zip(now).any(|(a, b)| (a - b).abs() > 1e-2);
            assert!(!moved, "{edge:?}, {open} out: {now:?} was {shadow:?}");
        }
    }
    Ok(())
}
