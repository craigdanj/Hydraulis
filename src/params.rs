//! Every automatable control of the organ.

use crate::dsp::rotary::RotorSpeed;
use crate::dsp::scanner::VibratoMode;
use ichos::prelude::*;

impl ParamEnum for RotorSpeed {
    const NAMES: &'static [&'static str] = &["Stop", "Slow", "Fast"];
    fn from_index(index: usize) -> Self {
        RotorSpeed::ALL[index.min(RotorSpeed::ALL.len() - 1)]
    }
    fn index(self) -> usize {
        self as usize
    }
}

impl ParamEnum for VibratoMode {
    const NAMES: &'static [&'static str] = &["Off", "V1", "V2", "V3", "C1", "C2", "C3"];
    fn from_index(index: usize) -> Self {
        VibratoMode::ALL[index.min(VibratoMode::ALL.len() - 1)]
    }
    fn index(self) -> usize {
        self as usize
    }
}

/// Drawbar footages as printed on the bars.
pub const FOOTAGES: [&str; 9] = ["16'", "5⅓'", "8'", "4'", "2⅔'", "2'", "1⅗'", "1⅓'", "1'"];

#[derive(Debug, Params)]
pub struct OrganParams {
    pub bar_16: IntParam,
    pub bar_5_13: IntParam,
    pub bar_8: IntParam,
    pub bar_4: IntParam,
    pub bar_2_23: IntParam,
    pub bar_2: IntParam,
    pub bar_1_35: IntParam,
    pub bar_1_13: IntParam,
    pub bar_1: IntParam,

    pub perc: BoolParam,
    pub perc_third: BoolParam,
    pub perc_soft: BoolParam,
    pub perc_fast: BoolParam,

    pub vibrato: EnumParam<VibratoMode>,

    pub click: FloatParam,
    pub leakage: FloatParam,
    pub tone: FloatParam,
    pub drive: FloatParam,

    pub rotary: BoolParam,
    pub rotor_speed: EnumParam<RotorSpeed>,
    pub rotary_width: FloatParam,
    pub rotary_balance: FloatParam,

    pub reverb: FloatParam,

    pub volume: FloatParam,
}

fn percent(id: &'static str, name: &'static str, default: f32) -> FloatParam {
    FloatParam::new(id, name, default, FloatRange::Linear { min: 0.0, max: 1.0 })
}

impl Default for OrganParams {
    fn default() -> Self {
        let bar = |id, name, default| IntParam::new(id, name, default, 0, 8);
        Self {
            bar_16: bar("bar16", "Drawbar 16'", 8),
            bar_5_13: bar("bar513", "Drawbar 5 1/3'", 8),
            bar_8: bar("bar8", "Drawbar 8'", 8),
            bar_4: bar("bar4", "Drawbar 4'", 0),
            bar_2_23: bar("bar223", "Drawbar 2 2/3'", 0),
            bar_2: bar("bar2", "Drawbar 2'", 0),
            bar_1_35: bar("bar135", "Drawbar 1 3/5'", 0),
            bar_1_13: bar("bar113", "Drawbar 1 1/3'", 0),
            bar_1: bar("bar1", "Drawbar 1'", 0),

            perc: BoolParam::new("perc", "Percussion", false),
            perc_third: BoolParam::new("perc_third", "Percussion Third", true),
            perc_soft: BoolParam::new("perc_soft", "Percussion Soft", false),
            perc_fast: BoolParam::new("perc_fast", "Percussion Fast", true),

            vibrato: EnumParam::new("vibrato", "Vibrato & Chorus", VibratoMode::C3),

            click: percent("click", "Key Click", 0.45),
            leakage: percent("leakage", "Leakage", 0.25),
            tone: FloatParam::new(
                "tone",
                "Tone",
                7_000.0,
                FloatRange::skewed_around(1_500.0, 20_000.0, 6_000.0),
            )
            .with_unit(" Hz")
            .with_decimals(0),
            drive: percent("drive", "Drive", 0.15),

            rotary: BoolParam::new("rotary", "Rotary Speaker", true),
            rotor_speed: EnumParam::new("rotor_speed", "Rotor Speed", RotorSpeed::Slow),
            rotary_width: percent("rotary_width", "Rotary Width", 0.8),
            rotary_balance: FloatParam::new(
                "rotary_balance",
                "Horn/Drum Balance",
                0.0,
                FloatRange::Linear {
                    min: -1.0,
                    max: 1.0,
                },
            ),

            reverb: percent("reverb", "Reverb", 0.2),
            volume: FloatParam::new(
                "volume",
                "Volume",
                -6.0,
                FloatRange::Linear {
                    min: -40.0,
                    max: 6.0,
                },
            )
            .with_unit(" dB")
            .with_decimals(1),
        }
    }
}

impl OrganParams {
    /// The drawbars, 16' first.
    pub fn drawbars(&self) -> [&IntParam; 9] {
        [
            &self.bar_16,
            &self.bar_5_13,
            &self.bar_8,
            &self.bar_4,
            &self.bar_2_23,
            &self.bar_2,
            &self.bar_1_35,
            &self.bar_1_13,
            &self.bar_1,
        ]
    }
}
