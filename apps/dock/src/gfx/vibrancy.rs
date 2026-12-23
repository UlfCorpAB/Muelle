//! The vibrancy of macOS glass: what shows through it is more saturated
//! than the desktop behind, so a wallpaper's colours glow through the frost
//! instead of turning grey. Liquid glass also lets some of the sharp desktop
//! through, being frosted only lightly.
//!
//! Both are one Direct2D colour matrix over the host backdrop, built as a
//! composition effect: no capture, no shader of our own, nothing per frame.
//! If Windows refuses the effect, the glass keeps the plain backdrop.

use std::cell::RefCell;

use windows::{
    Foundation::{IPropertyValue, PropertyValue},
    Graphics::Effects::{
        IGraphicsEffect, IGraphicsEffect_Impl, IGraphicsEffectSource, IGraphicsEffectSource_Impl,
    },
    UI::Composition::{
        CompositionBrush, CompositionEffectBrush, CompositionEffectFactory,
        CompositionEffectSourceParameter, CompositionSurfaceBrush,
    },
    Win32::{
        Foundation::{E_BOUNDS, E_INVALIDARG},
        Graphics::Direct2D::{CLSID_D2D1AlphaMask, CLSID_D2D1ColorMatrix},
        System::WinRT::Graphics::Direct2D::{
            GRAPHICS_EFFECT_PROPERTY_MAPPING, IGraphicsEffectD2D1Interop,
            IGraphicsEffectD2D1Interop_Impl,
        },
    },
    core::{GUID, HSTRING, Interface, PCWSTR, Result, h, implement},
};

use super::Gfx;

/// The name the backdrop goes by inside the effect.
fn source_name() -> &'static HSTRING {
    h!("backdrop")
}

/// Direct2D's colour matrix effect (CLSID_D2D1ColorMatrix): its matrix,
/// alpha mode and output clamping, by property index.
#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct ColorMatrix {
    /// Row-major 5×4: rows are the red, green, blue and alpha inputs and a
    /// constant; columns the red, green, blue and alpha outputs.
    matrix: [f32; 20],
}

/// Saturation `saturation` (1.0: unchanged) around Rec. 709 luminance, and
/// alpha scaled by `opacity`.
fn vibrancy_matrix(saturation: f32, opacity: f32) -> [f32; 20] {
    let (r, g, b) = (0.2126, 0.7152, 0.0722);
    let keep = 1.0 - saturation;
    #[rustfmt::skip]
    let matrix = [
        r * keep + saturation, r * keep,              r * keep,              0.0,
        g * keep,              g * keep + saturation, g * keep,              0.0,
        b * keep,              b * keep,              b * keep + saturation, 0.0,
        0.0,                   0.0,                   0.0,                   opacity,
        0.0,                   0.0,                   0.0,                   0.0,
    ];
    matrix
}

/// What glass in a shape of its own does to what shows through it.
#[derive(Clone, Copy, Debug)]
pub struct Tone {
    /// Saturation, 1.0 being unchanged.
    pub vibrancy: f32,
    /// How much brighter it gets, and the light that is added to all of it.
    pub gain: f32,
    pub lift: f32,
}

impl Tone {
    pub(super) fn matrix(self) -> [f32; 20] {
        let mut matrix = vibrancy_matrix(self.vibrancy, 1.0);
        for row in matrix.as_chunks_mut::<4>().0.iter_mut().take(3) {
            row.iter_mut().for_each(|cell| *cell *= self.gain);
        }
        matrix[16..19].fill(self.lift);
        matrix
    }
}

impl IGraphicsEffect_Impl for ColorMatrix_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(HSTRING::new())
    }

    fn SetName(&self, _name: &HSTRING) -> Result<()> {
        Ok(())
    }
}

impl IGraphicsEffectSource_Impl for ColorMatrix_Impl {}

impl IGraphicsEffectD2D1Interop_Impl for ColorMatrix_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(CLSID_D2D1ColorMatrix)
    }

    /// Nothing is animated: no property is looked up by name.
    fn GetNamedPropertyMapping(
        &self,
        _name: &PCWSTR,
        _index: *mut u32,
        _mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        Err(E_INVALIDARG.into())
    }

    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(3)
    }

    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        match index {
            // D2D1_COLORMATRIX_PROP_COLOR_MATRIX
            0 => PropertyValue::CreateSingleArray(&self.matrix)?.cast(),
            // D2D1_COLORMATRIX_PROP_ALPHA_MODE: premultiplied, the default.
            1 => PropertyValue::CreateUInt32(1)?.cast(),
            // D2D1_COLORMATRIX_PROP_CLAMP_OUTPUT: keep colours in range.
            2 => PropertyValue::CreateBoolean(true)?.cast(),
            _ => Err(E_BOUNDS.into()),
        }
    }

    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        if index == 0 {
            CompositionEffectSourceParameter::Create(source_name())?.cast()
        } else {
            Err(E_BOUNDS.into())
        }
    }

    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}

/// Direct2D's alpha mask effect (CLSID_D2D1AlphaMask): `source` only where
/// the mask is opaque.
#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct AlphaMask {
    source: IGraphicsEffectSource,
}

fn mask_name() -> &'static HSTRING {
    h!("mask")
}

impl IGraphicsEffect_Impl for AlphaMask_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(HSTRING::new())
    }

    fn SetName(&self, _name: &HSTRING) -> Result<()> {
        Ok(())
    }
}

impl IGraphicsEffectSource_Impl for AlphaMask_Impl {}

impl IGraphicsEffectD2D1Interop_Impl for AlphaMask_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(CLSID_D2D1AlphaMask)
    }

    fn GetNamedPropertyMapping(
        &self,
        _name: &PCWSTR,
        _index: *mut u32,
        _mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        Err(E_INVALIDARG.into())
    }

    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(0)
    }

    fn GetProperty(&self, _index: u32) -> Result<IPropertyValue> {
        Err(E_BOUNDS.into())
    }

    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        match index {
            0 => Ok(self.source.clone()),
            1 => CompositionEffectSourceParameter::Create(mask_name())?.cast(),
            _ => Err(E_BOUNDS.into()),
        }
    }

    fn GetSourceCount(&self) -> Result<u32> {
        Ok(2)
    }
}

/// Effect factories already made, by vibrancy and frost: a theme uses at
/// most two, and the menu bar rebuilds every minute for its clock.
/// A copy of `Gfx` starts with the same factories (they are shared COM objects).
#[derive(Clone, Default)]
pub(super) struct Factories(RefCell<Vec<((u8, u8), CompositionEffectFactory)>>);

impl Gfx {
    /// What shows through glass: the host backdrop with its saturation at
    /// `vibrancy` percent (100: unchanged) and `frost` of 255 of it over the
    /// sharp desktop. The plain backdrop when neither changes anything, or
    /// when Windows cannot make the effect.
    pub fn backdrop(&self, vibrancy: u8, frost: u8) -> anyhow::Result<CompositionBrush> {
        let host: CompositionBrush = self.compositor.CreateHostBackdropBrush()?.cast()?;
        if vibrancy == 100 && frost == 255 {
            return Ok(host);
        }
        match self.vibrant(vibrancy, frost, &host) {
            Ok(brush) => Ok(brush),
            Err(error) => {
                muelle_shell::log::line(&format!("vibrancia no disponible: {error}"));
                Ok(host)
            }
        }
    }

    /// Frosted glass in the shape of `mask`. `None` if Windows cannot make the
    /// effect.
    pub fn shaped_backdrop(
        &self,
        tone: Tone,
        mask: &CompositionSurfaceBrush,
    ) -> Option<CompositionEffectBrush> {
        self.shaped(tone, mask)
            .inspect_err(|error| {
                muelle_shell::log::line(&format!("cristal con forma no disponible: {error}"));
            })
            .ok()
    }

    fn shaped(&self, tone: Tone, mask: &CompositionSurfaceBrush) -> Result<CompositionEffectBrush> {
        let vivid: IGraphicsEffectSource = ColorMatrix {
            matrix: tone.matrix(),
        }
        .into();
        let effect: IGraphicsEffect = AlphaMask { source: vivid }.into();
        let brush = self
            .compositor
            .CreateEffectFactory(&effect)?
            .CreateBrush()?;
        let host = self.compositor.CreateHostBackdropBrush()?;
        brush.SetSourceParameter(source_name(), &host)?;
        brush.SetSourceParameter(mask_name(), mask)?;
        Ok(brush)
    }

    fn vibrant(
        &self,
        vibrancy: u8,
        frost: u8,
        host: &CompositionBrush,
    ) -> Result<CompositionBrush> {
        let key = (vibrancy, frost);
        let cached = self
            .vibrancy
            .0
            .borrow()
            .iter()
            .find(|(made_for, _)| *made_for == key)
            .map(|(_, factory)| factory.clone());
        let factory = match cached {
            Some(factory) => factory,
            None => {
                let effect: IGraphicsEffect = ColorMatrix {
                    matrix: vibrancy_matrix(f32::from(vibrancy) / 100.0, f32::from(frost) / 255.0),
                }
                .into();
                let factory = self.compositor.CreateEffectFactory(&effect)?;
                self.vibrancy.0.borrow_mut().push((key, factory.clone()));
                factory
            }
        };
        let brush = factory.CreateBrush()?;
        brush.SetSourceParameter(source_name(), host)?;
        brush.cast()
    }
}

#[cfg(test)]
mod tests {
    use super::{Tone, vibrancy_matrix};

    fn apply(matrix: &[f32; 20], [r, g, b, a]: [f32; 4]) -> [f32; 4] {
        std::array::from_fn(|out| {
            r * matrix[out]
                + g * matrix[4 + out]
                + b * matrix[8 + out]
                + a * matrix[12 + out]
                + matrix[16 + out]
        })
    }

    #[test]
    fn greys_stay_grey_and_colours_grow_more_vivid() {
        let matrix = vibrancy_matrix(1.7, 1.0);
        let grey = apply(&matrix, [0.4, 0.4, 0.4, 1.0]);
        assert!(grey[..3].iter().all(|channel| (channel - 0.4).abs() < 1e-5));
        let [r, g, b, a] = apply(&matrix, [0.8, 0.4, 0.3, 1.0]);
        assert!(r > 0.8 && g < 0.4 && b < 0.3);
        assert!((a - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_tone_should_brighten_without_touching_what_is_transparent() {
        let tone = Tone {
            vibrancy: 1.0,
            gain: 1.5,
            lift: 0.1,
        };
        let [r, g, b, a] = apply(&tone.matrix(), [0.2, 0.4, 0.6, 1.0]);
        assert!((r - 0.4).abs() < 1e-5 && (g - 0.7).abs() < 1e-5 && (b - 1.0).abs() < 1e-5);
        assert!((a - 1.0).abs() < 1e-6);
    }

    #[test]
    fn unchanged_saturation_is_the_identity_and_frost_scales_only_alpha() {
        let matrix = vibrancy_matrix(1.0, 0.6);
        let [r, g, b, a] = apply(&matrix, [0.2, 0.5, 0.9, 1.0]);
        assert!((r - 0.2).abs() < 1e-5 && (g - 0.5).abs() < 1e-5 && (b - 0.9).abs() < 1e-5);
        assert!((a - 0.6).abs() < 1e-6);
    }
}
