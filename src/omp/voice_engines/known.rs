//! What OMP does not print of the engines on this computer: what each is
//! good at, and which files it is made of, by which the app tells whether
//! one is there and how far its download is.
//!
//! OMP gives a file its name once the whole of it is there: until then it is
//! beside that, with an ending.

use std::path::{Path, PathBuf};
use std::{env, fs};

use crate::model::voice::engines::{Hears, Ready};

pub(super) struct Known {
    /// Its id in OMP's catalog.
    pub(super) id: &'static str,
    pub(super) about: &'static str,
    pub(super) hears: Hears,
    /// Its folder in OMP's cache of models.
    folder: &'static str,
    /// Its files and how large each is, as they were in December 2026. One
    /// that is changed since is only told a little wrong while it loads.
    files: &'static [(&'static str, u64)],
}

/// In the order they are listed: the best first, then the least.
const ALL: [Known; 7] = [
    Known {
        id: "fluid-speech-pro",
        about: "25 European languages. The most accurate, also in noise",
        hears: Hears::Itself,
        folder: "FluidVoice-Labs/fluid-speech-pro-onnx",
        files: &[
            ("encoder-model.int8.onnx", 955_592),
            ("encoder-model.int8.onnx.data", 745_971_712),
            ("decoder.int8.onnx", 4_797),
            ("decoder.int8.onnx.data", 47_251_456),
            ("joiner.int8.onnx", 2_754),
            ("joiner.int8.onnx.data", 6_564_352),
            ("vocab.txt", 93_939),
        ],
    },
    Known {
        id: "parakeet-tdt-0.6b-v2",
        about: "English only, and the most accurate at it",
        hears: Hears::English,
        folder: "csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8",
        files: &[
            ("encoder.int8.onnx", 652_282_309),
            ("decoder.int8.onnx", 7_257_753),
            ("joiner.int8.onnx", 1_739_080),
            ("tokens.txt", 9_384),
        ],
    },
    Known {
        id: "nemotron-streaming-en-0.6b",
        about: "English only. Writes each word as you say it, less accurately",
        hears: Hears::English,
        folder: "csukuangfj2/sherpa-onnx-nemotron-speech-streaming-en-0.6b-160ms-int8-2026-04-25",
        files: &[
            ("encoder.int8.onnx", 652_916_849),
            ("decoder.int8.onnx", 7_257_753),
            ("joiner.int8.onnx", 1_735_862),
            ("tokens.txt", 8_952),
        ],
    },
    Known {
        id: "gigaam-multilingual-v2",
        about: "21 languages, among them Russian, Kazakh, Uzbek and Tatar",
        hears: Hears::Itself,
        folder: "mercxry/sherpa-onnx-gigaam-multilingual-v2-e2e-int8/9a5fe011966fc4a9292e800bd00522a9ebb75de0",
        files: &[
            ("encoder.int8.onnx", 777_709_751),
            ("decoder.onnx", 8_442_683),
            ("joiner.onnx", 6_895_150),
            ("tokens.txt", 40_401),
        ],
    },
    Known {
        id: "whisper-large-v3-turbo",
        about: "99 languages, the most of all. Slower than the others",
        hears: Hears::Told,
        folder: "onnx-community/whisper-large-v3-turbo",
        files: &[
            ("onnx/encoder_model_q4.onnx", 424_942_775),
            ("onnx/decoder_model_merged_q4.onnx", 334_147_222),
            ("tokenizer.json", 2_480_617),
            ("tokenizer_config.json", 282_843),
            ("generation_config.json", 3_897),
            ("config.json", 1_332),
            ("preprocessor_config.json", 340),
        ],
    },
    Known {
        id: "whisper-small",
        about: "Many languages. Light on the computer, less accurate",
        hears: Hears::Told,
        folder: "onnx-community/whisper-small",
        files: &[
            ("onnx/encoder_model_quantized.onnx", 92_326_160),
            ("onnx/decoder_model_merged_quantized.onnx", 156_750_845),
            ("tokenizer.json", 2_480_466),
            ("tokenizer_config.json", 282_683),
            ("generation_config.json", 3_893),
            ("config.json", 2_227),
            ("preprocessor_config.json", 339),
        ],
    },
    Known {
        id: "whisper-base",
        about: "Many languages. The smallest and fastest, the least accurate",
        hears: Hears::Told,
        folder: "onnx-community/whisper-base",
        files: &[
            ("onnx/encoder_model_quantized.onnx", 23_201_314),
            ("onnx/decoder_model_merged_quantized.onnx", 53_693_315),
            ("tokenizer.json", 2_480_466),
            ("tokenizer_config.json", 282_682),
            ("generation_config.json", 3_832),
            ("config.json", 2_243),
            ("preprocessor_config.json", 339),
        ],
    },
];

/// Where the engine of this id is in the list; one that is not known comes
/// after those that are.
pub(super) fn place(id: &str) -> usize {
    let at = ALL.iter().position(|of| of.id == id);
    at.unwrap_or(ALL.len())
}

impl Known {
    pub(super) fn of(id: &str) -> Option<&'static Self> {
        ALL.iter().find(|of| of.id == id)
    }

    /// Whether it is in the cache at `cache`, whole.
    pub(super) fn ready(&self, cache: &Path) -> Ready {
        let folder = cache.join(self.folder);
        let there = |(file, _): &(&str, u64)| {
            let at = folder.join(file).metadata();
            at.is_ok_and(|of| of.is_file() && of.len() > 0)
        };
        if self.files.iter().all(there) {
            Ready::Yes
        } else {
            Ready::Missing((self.size() as f64 / 1e6).round() as u32)
        }
    }

    fn size(&self) -> u64 {
        self.files.iter().map(|(_, size)| size).sum()
    }

    /// How many percent of it are there, those of files that are not whole
    /// among them. It is not said to be there before OMP says so.
    pub(super) fn percent(&self, cache: &Path) -> u8 {
        let folder = cache.join(self.folder);
        let there: u64 = self
            .files
            .iter()
            .map(|(file, size)| {
                let parts = parts(&folder.join(file)).map(|part| length(&part));
                let whole = length(&folder.join(file));
                parts.chain([whole]).max().unwrap_or(0).min(*size)
            })
            .sum();
        (there * 100 / self.size()).min(99) as u8
    }

    /// Removes what a download that was ended left of files.
    pub(super) fn sweep(&self, cache: &Path) {
        let folder = cache.join(self.folder);
        for part in self
            .files
            .iter()
            .flat_map(|(file, _)| parts(&folder.join(file)))
        {
            if let Err(error) = fs::remove_file(&part) {
                log::warn!("618code: {} is left over: {error}", part.display());
            }
        }
    }
}

fn length(file: &Path) -> u64 {
    file.metadata().map_or(0, |of| of.len())
}

/// What there is of the file while it is loaded: beside it, with one of the
/// endings OMP's two ways to load give it.
fn parts(file: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let endings = [format!("{name}.part"), format!("{name}.tmp.")];
    let beside = file.parent().and_then(|folder| fs::read_dir(folder).ok());
    let beside = beside.into_iter().flatten().flatten();
    beside.map(|of| of.path()).filter(move |at| {
        let name = at.file_name().unwrap_or_default().to_string_lossy();
        name == endings[0] || name.starts_with(&endings[1])
    })
}

/// Where OMP keeps its models.
pub(super) fn cache() -> PathBuf {
    cache_in(&env::home_dir().unwrap_or_default(), |name| {
        env::var_os(name).map(|value| value.to_string_lossy().into_owned())
    })
}

/// The same, by OMP's own rule: in its folder in the user's, with a folder
/// in that for each profile but the default one. The default one's may be
/// anywhere. Where it is not, it is under what the system has for caches, if
/// OMP was given a folder there.
fn cache_in(home: &Path, set: impl Fn(&str) -> Option<String>) -> PathBuf {
    let set_to = |name: &str| set(name).filter(|value| !value.is_empty());
    let profile = |named: Option<String>| {
        let name = named?.trim().to_owned();
        (!name.is_empty() && name != "default").then_some(name)
    };
    let root = home.join(set_to("PI_CONFIG_DIR").unwrap_or_else(|| ".omp".to_owned()));
    let of = |profile: &Option<String>| match profile {
        Some(name) => root.join("profiles").join(name),
        None => root.clone(),
    };
    // The first one that is set holds, be it to nothing.
    let used = profile(set("OMP_PROFILE").or_else(|| set("PI_PROFILE")));
    if used.is_none()
        && let Some(agent) = set_to("PI_CODING_AGENT_DIR")
    {
        // An OMP in a profile tells this to what it starts, with the profile.
        let agent = std::path::absolute(&agent).unwrap_or_else(|_| agent.into());
        let told = profile(set("PI_PROFILE")).map(|name| of(&Some(name)).join("agent"));
        if Some(&agent) != told.as_ref() && agent != root.join("agent") {
            return agent.join(MODELS);
        }
    }
    let caches = set_to("XDG_CACHE_HOME").map(|caches| Path::new(&caches).join("omp"));
    let caches = caches.map(|caches| match &used {
        Some(name) => caches.join("profiles").join(name),
        None => caches,
    });
    let caches = caches.filter(|folder| folder.exists());
    caches
        .unwrap_or_else(|| of(&used).join("agent"))
        .join(MODELS)
}

const MODELS: &str = "cache/tiny-models";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn the_models_are_where_omp_has_them_for_the_profile() {
        let home = Folder::new("speech-home", &[("caches/omp/profiles/work/a", "")]);
        let at = |set: &[(&str, &str)]| {
            let value = |name: &str| {
                let found = set.iter().find(|(of, _)| *of == name);
                found.map(|(_, value)| (*value).to_owned())
            };
            let cache = cache_in(&home, value);
            let cache = cache.strip_prefix(&*home).unwrap_or(&cache);
            cache.parent().unwrap().parent().unwrap().to_path_buf()
        };
        let caches = home.join("caches");
        let caches = ("XDG_CACHE_HOME", caches.to_str().unwrap());
        let work = ("OMP_PROFILE", "work");
        let agent = ("PI_CODING_AGENT_DIR", "/elsewhere");
        for (set, expected) in [
            (&[][..], ".omp/agent"),
            (&[work], ".omp/profiles/work/agent"),
            (&[("PI_PROFILE", "work")], ".omp/profiles/work/agent"),
            // Set to nothing, it is the default one all the same.
            (&[("OMP_PROFILE", ""), ("PI_PROFILE", "work")], ".omp/agent"),
            (&[("OMP_PROFILE", "default")], ".omp/agent"),
            (
                &[("PI_CONFIG_DIR", ".mine"), work],
                ".mine/profiles/work/agent",
            ),
            (&[agent], "/elsewhere"),
            // A profile is where it is, whatever else is told.
            (&[agent, work], ".omp/profiles/work/agent"),
            (&[caches], "caches/omp"),
            (&[caches, agent], "/elsewhere"),
            (&[caches, work], "caches/omp/profiles/work"),
            (
                &[caches, ("OMP_PROFILE", "home")],
                ".omp/profiles/home/agent",
            ),
        ] {
            assert_eq!(at(set), Path::new(expected), "{set:?}");
        }
    }
}
