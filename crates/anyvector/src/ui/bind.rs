//! What AnyVector does with each item of the interface (`data.rs`): the command it runs, and the
//! state (checked, enabled, caption) that depends on the open document or the settings.
//!
//! Items are matched by the first 8 characters of their id (unique across the data, checked by
//! a test). Items without a command here are drawn too; choosing one says the
//! feature is not available yet.

use crate::app::{Toolbar, AnyVectorApp};
use crate::commands::{Cmd, OptionsPage};
use crate::dockers::DockerId;
use crate::docview::ViewMode as Vm;
use crate::settings::ButtonSize as Bs;
use crate::tools::{NodeOp as No, ToolId};
use vector_core::ops::{Align as Al, Distribute as Di, Order as Ord, Shaping as Sh};
use vector_core::ObjKind;

fn key(id: &str) -> String {
    id.get(..8).unwrap_or(id).to_ascii_lowercase()
}

/// The docker an item opens or closes.
pub fn docker(id: &str) -> Option<DockerId> {
    use DockerId::*;
    Some(match key(id).as_str() {
        "04a77e15" => Properties,
        "e43994ae" => Objects,
        "9358a318" => Pages,
        "4b1c8283" => Comments,
        "3d53b40b" => ObjectData,
        "63effeaf" => ObjectStyles,
        "02001a9b" => Symbols,
        "69bd2621" => FindReplace,
        "310116d8" => Export,
        "873752e4" => AiGenerate,
        "0e49ebd7" => Transform,
        "7cc421a7" => Coordinates,
        "951d24f7" => LiveGuides,
        "97333517" => Guidelines,
        "b62f9a91" => AlignDistribute,
        "09215573" => FitObjectsToPath,
        "c8310ff7" => StepRepeat,
        "567a8429" => Shape,
        "44312089" => Corners,
        "8c85ccdb" => JoinCurves,
        "d923f524" => Text,
        "fbfcd0dc" => FontSampler,
        "802ad2b1" => Glyphs,
        "f52f22e1" => ArtisticMedia,
        "9b55e315" => BitmapMask,
        "3a164e73" => PhotoCocktail,
        "9bd85179" => Pointillizer,
        "61510f04" => Bevel,
        "fd79d707" => Blend,
        "bfdab3ff" => Contour,
        "ae48e7d5" => Envelope,
        "224003f8" => Extrude,
        "0f8e4a13" => Lens,
        "890c4144" => Color,
        "2fe15ca2" => Palettes,
        "a80c1edb" => ColorStyles,
        "90b89956" => ColorProofing,
        "5e0b45a7" => Assets,
        "9eae19d7" => Tray,
        "b5f98c93" => LinksRollovers,
        "d8236cde" => Sources,
        "00274f94" => Views,
        "1625e7e0" => History,
        "f1bc995a" => Scripts,
        _ => return None,
    })
}

/// The tool an item selects (toolbox and Create Object menu).
pub fn tool(id: &str) -> Option<ToolId> {
    match key(id).as_str() {
        // the Common Shape button on the Smart Drawing property bar
        "aa8ee767" => Some(ToolId::CommonShapes),
        _ => crate::tools::item_tools(id).first().copied(),
    }
}

/// The command an item runs, if AnyVector has it.
pub fn cmd(id: &str) -> Option<Cmd> {
    use Cmd::*;
    match id {
        "vector:report-bug-new" => return Some(ReportBug),
        "vector:view-bugs" => return Some(ViewReportedBugs),
        "vector:toggle-view" => return Some(ToggleView),
        "vector:quick-dimensions" => return Some(QuickDimensions),
        "vector:divide-rectangle" => return Some(DivideRectangle),
        "vector:distribute-left" => return Some(Distribute(Di::Left)),
        "vector:distribute-center-h" => return Some(Distribute(Di::CenterH)),
        "vector:distribute-right" => return Some(Distribute(Di::Right)),
        "vector:distribute-spacing-h" => return Some(Distribute(Di::SpacingH)),
        "vector:distribute-top" => return Some(Distribute(Di::Top)),
        "vector:distribute-center-v" => return Some(Distribute(Di::CenterV)),
        "vector:distribute-bottom" => return Some(Distribute(Di::Bottom)),
        "vector:distribute-spacing-v" => return Some(Distribute(Di::SpacingV)),
        "vector:send-to-cutter" => return Some(SendToCutter),
        _ => {}
    }
    if let Some(d) = docker(id) {
        return Some(Docker(d));
    }
    if let Some(t) = tool(id) {
        return Some(Tool(t));
    }
    let k = key(id);
    if crate::propbar::handles(&k) {
        return u32::from_str_radix(&k, 16).ok().map(BarOption);
    }
    Some(match k.as_str() {
        // File
        "0c63f985" => New,
        "6fa83f1b" => NewFromTemplate,
        "6d1ac655" => QuickAiGenerate,
        "7494f1db" | "d5ee5f1b" => Open,
        "30a171f9" => Close,
        "70b9f345" => CloseAll,
        "a753c6bf" => Save,
        "976945e5" => SaveAs,
        "b1c96d19" => SaveAsTemplate,
        "bc7fffbc" => Revert,
        "2395f722" => SelectTwain,
        "c1d9fc88" => SelectWia,
        "42e3dd88" => Acquire,
        "38b19e74" => Import,
        "637e6cb5" => Export,
        "775f7592" => ExportForOffice,
        "83cbee7a" => ExportForWeb,
        "7f02856a" => ExportForWordPress,
        "fefc835f" => ExportDockerAddSelection,
        "a65f7989" => ExportDockerAddPage,
        "f26dff5a" => ExportDockerAddAllPages,
        "abc4003c" => SendToMail,
        "b13f2fe3" => PublishPdf,
        "07d27600" => PrintMergeCreate,
        "95ade215" => PrintMergeEdit,
        "58d33701" => PrintMergePerform,
        "a3cecdca" => PrintMergeNewDoc,
        "354afb98" => Print,
        "ef796484" => PrintPreview,
        "b6717cc6" => DocumentProperties,
        "4da548b3" => Exit,
        // Edit
        "2ea60ebc" | "a48d2b1d" => Undo,
        "e9bab1cc" | "00b0ca0e" => Redo,
        "578d7999" => Repeat,
        "fdcebc32" => Cut,
        "0bd917f1" => Copy,
        "7f11861a" => CopyPropertiesFrom,
        "566d29b9" => Paste,
        "e3f7d803" => PasteSpecial,
        "83ef9b60" => PasteInView,
        "e35bb0a2" => BringIntoFocus,
        "4d581aed" => ExitFocusMode,
        "9633cb4b" => Delete,
        "acddd2ab" => Duplicate,
        "2a57e226" => Clone,
        "719c6a7f" => SelectAll,
        "2c6943f8" => SelectAllText,
        "baaf437c" => SelectAllGuides,
        "d89d720d" => SelectAllNodes,
        // View
        "a6c42006" => ViewMode(Vm::Wireframe),
        "9ddca7de" => ViewMode(Vm::Normal),
        "b028c173" => ViewMode(Vm::Enhanced),
        "f6bdc21f" => ViewMode(Vm::Pixels),
        "f8f78383" => ViewMode(Vm::PatternPreview),
        "1006aa58" => ToggleSimulateOverprints,
        "e974de8f" => PreviewSelectedOnly,
        "a1755f18" => ToggleMultipageView,
        "d228aab6" => ToggleProofColors,
        "ec4e340a" => ToggleRasterizeEffects,
        "aa736318" => TogglePrintableArea,
        "d2f39ffc" => ToggleBaselineGrid,
        "af840f74" => ToggleAlignmentGuides,
        "652432a3" => ToggleDynamicGuides,
        "78e66339" => ToggleDocNavigator,
        "67d46f18" => ToggleScrollbars,
        "6649a781" => SnapToPixels,
        "27909131" => SnapToBaseline,
        "ffcf304a" => FullScreenPreview,
        "f5e2851e" => ZoomIn,
        "a0ab061b" => ZoomOut,
        "258b2ca7" => ZoomToAll,
        "13c392c2" => ZoomToSelected,
        "038624cc" => ZoomToPage,
        "6aeea9a9" => ZoomToWidth,
        "0ebc9861" => ZoomToHeight,
        "63386172" => TogglePageBorder,
        "fa09f677" => ToggleBleed,
        "9d138744" => ToggleGrid,
        "d8a11743" => TogglePixelGrid,
        "1c13fd63" => ToggleRulers,
        "42d58150" => ToggleGuidelines,
        "7e675465" => SnapToGrid,
        "93cc51ec" => SnapToGuides,
        "69429f9b" => SnapToObjects,
        "01f25739" => SnapToPage,
        "3ed71d4a" => SnapOff,
        // Layout
        "0ae1a453" => InsertPage,
        "6c845fee" => DuplicatePage,
        "63f168ed" => InsertPageAfter,
        "6d8dc5bb" => InsertPageBefore,
        "a065ce59" => GridSetup,
        "55217500" => RulerSetup,
        "e7e9d4ef" => GuidelinesSetup,
        "47be376a" => RenamePage,
        "2992d7c2" => DeletePage,
        "a0c9851a" => DeletePageNow,
        "b1972370" => GoToPage,
        "b7a53d45" => SwitchOrientation,
        "8b1f7d43" => PageSetup,
        "628ba1fc" => PageLayout,
        "7c0ff262" | "fc377693" => PageNumberSettings,
        "401bb957" => InsertPageNumber(0),
        "d886f2a9" => InsertPageNumber(1),
        "9412f972" => InsertPageNumber(2),
        "d3746821" => InsertPageNumber(3),
        "e7a0e339" => BorderGrommet,
        "d9980baa" => PageBackground,
        // Object
        "5c7f5320" | "56c98bdd" => PowerClipInside,
        "cc640243" => PowerClipExtract,
        "05fba88b" => PowerClipEdit,
        "41bc2824" | "e1250b38" => PowerClipFinish,
        "db89fd31" => NewSymbol,
        "ac1ab199" => RevertSymbol,
        // the right-click menu of the Shape tool
        "327f6e67" => Node(No::Add),
        "3ccffbe6" => Node(No::Delete),
        "51301cce" => Node(No::Join),
        "250dea69" => Node(No::Break),
        "e954934d" => Node(No::ToLine),
        "a5b34d19" => Node(No::ToCurve),
        "5237165f" => Node(No::Cusp),
        "fb14f1b9" => Node(No::Smooth),
        "9d785ad6" => Node(No::Symmetric),
        "1e7f9370" => Node(No::Reverse),
        "ea5af145" => Node(No::Extract),
        "bbe5f370" => Node(No::Close),
        "4fa762ef" => Node(No::ExtendClose),
        "aab11a42" => Node(No::Reduce),
        "5dbc0ac0" => Node(No::Elastic),
        "aa3248ad" => ClearTransformations,
        "22019134" => ClearEffect,
        "b4d285f5" => FlattenEffects,
        "c40efbe2" => Align(Al::Left),
        "7cd35393" => Align(Al::Right),
        "cb1fe9bc" => Align(Al::Top),
        "e098b69c" => Align(Al::Bottom),
        "d02d723a" => Align(Al::CenterH),
        "a0623adf" => Align(Al::CenterV),
        "0af1990d" => CenterToPage,
        "b5d060f8" => AlignTo(Al::CenterH),
        "ce047d7b" => AlignTo(Al::CenterV),
        "60474858" => AlignPixelGrid,
        "8d55a179" => OrderInFrontOf,
        "37350e1d" => OrderBehind,
        "3cc3c766" => ShowObjects,
        "2b3ce277" => OverprintFill,
        "9449912d" => OverprintOutline,
        "4d56eb25" => OverprintBitmap,
        "afeb6d4b" => ObjectHinting,
        "a39f3c03" => PowerClipEmptyFrame,
        "8dbba109" => PowerClipLock,
        "7dcf4624" => PowerClipPlace(0),
        "02afe656" => PowerClipPlace(1),
        "38eae9c9" => PowerClipPlace(2),
        "3e2c1035" => PowerClipPlace(3),
        "4b490037" => CopyPowerClipFrom,
        "491bf259" => CopyEffectFrom(0),
        "2a7f48cd" => CopyEffectFrom(1),
        "ac5e01d5" => CopyEffectFrom(2),
        "d1045d39" => CopyEffectFrom(3),
        "18b06539" => CopyEffectFrom(4),
        "5dd0406f" => CopyEffectFrom(5),
        "436e078d" => CopyEffectFrom(6),
        "ebfded0b" => CopyEffectFrom(7),
        "0a8fe4f6" => CloneEffectFrom(2),
        "aaf0bfca" => CloneEffectFrom(3),
        "90a97c8e" => CloneEffectFrom(4),
        "f57b55f2" => CloneEffectFrom(6),
        "791feb95" => Order(Ord::ToFront),
        "553be3d7" => Order(Ord::ToBack),
        "e4236e2d" => Order(Ord::ToFront),
        "0a193450" => Order(Ord::ToBack),
        "c2c8b9af" => Order(Ord::ForwardOne),
        "39719a6b" => Order(Ord::BackOne),
        "960c4ff7" => ReverseOrder,
        "fa1b04d9" => Group,
        "956d52ab" => Ungroup,
        "334df241" => UngroupAll,
        "16663755" => HideObject,
        "19dfe668" => ShowAllObjects,
        "93df99b7" => Lock,
        "6eefcc0a" => Unlock,
        "f69458db" => UnlockAll,
        "75a2edbf" => Shaping(Sh::Weld),
        "4bded94c" => Shaping(Sh::Trim),
        "39da5dcb" => Shaping(Sh::Intersect),
        "7cc72f44" => Shaping(Sh::Simplify),
        "50b4cd7c" => Shaping(Sh::FrontMinusBack),
        "0e0e797a" => Shaping(Sh::BackMinusFront),
        "cc6dbca6" => Shaping(Sh::Boundary),
        "fd1f7ae5" => Combine,
        "4cc429f8" => BreakApart,
        "733929f3" => MirrorH,
        "b7a3e383" => MirrorV,
        "1f9c05cc" => AddPerspective,
        "d3958684" => ConvertToCurves,
        "23c299c6" => ConvertToBitmap,
        "1807923b" => OutlineToObject,
        "6091fadd" => CreateCutContour,
        // Bitmaps
        "fd1fa568" => AutoAdjust,
        "dda8d885" => ResampleBitmap,
        "5da66ea3" => QuickTrace,
        "ee58bc6b" => OutlineTrace(0),
        "9c83e0c4" => OutlineTrace(1),
        "f215c98a" => OutlineTrace(2),
        "6117d063" => OutlineTrace(3),
        "7048176c" => OutlineTrace(4),
        "441947ba" => OutlineTrace(5),
        "fbd9185a" => CenterlineTrace(0),
        "9d0e1398" => CenterlineTrace(1),
        "5299c463" => RepeatLastTrace,
        "ad1a59ed" => OpenLastTraceSettings,
        "3aebb48f" => StraightenImage,
        "b626efbc" => ImageAdjustmentLab,
        "97a24652" => RemoveJpegArtifacts,
        "ce3103fb" => EditBitmap,
        "548db202" => RemoveBackground,
        "ed78d5c3" => CropBitmap,
        "f3854dcf" => BitmapMode(0),
        "380bce78" => BitmapMode(1),
        "64f99747" => BitmapMode(2),
        "690eb29c" => BitmapMode(3),
        "e9e9536f" => BitmapMode(4),
        "d8190f03" => BitmapMode(5),
        "2aef7950" => BitmapMode(6),
        "6740725f" => AutoInflateBitmap,
        "f74c6a04" => ManualInflateBitmap,
        "f65ac2e0" => BitmapBreakLink,
        "3ea2c74a" => BitmapUpdateLink,
        // Text
        "44fbfba3" => EditText,
        "ce76dbb0" => ConvertText,
        "f691b9b4" => FitTextToPath,
        "07e279e9" => StraightenText,
        "61590635" => WritingTools(0),
        "28a27749" => WritingTools(1),
        "1751022f" => WritingTools(2),
        "0047290d" => QuickCorrect,
        "990257a9" => TextLanguage,
        "bafdebcd" => WritingToolsSettings,
        "80c604b0" => TextTabs,
        "fb7b7c14" => TextColumns,
        "fbbcc9c8" => TextBullets,
        "be9681aa" => TextDropCap,
        "fd25b78d" => TextStatistics,
        "a1bb5e8e" => InsertFormatCode(0),
        "0955ab18" => InsertFormatCode(1),
        "f78f2eb8" => InsertFormatCode(2),
        "241983e1" => InsertFormatCode(3),
        "5866fa37" => InsertFormatCode(4),
        "cc8da443" => InsertFormatCode(5),
        "820201cd" => InsertFormatCode(6),
        "6b6fec86" => InsertFormatCode(7),
        "35670d21" => InsertFormatCode(8),
        "b9f6c3a1" => InsertFormatCode(9),
        "e862105d" => CustomHyphens,
        "4aeaf1c5" => ToggleNonPrinting,
        "e2f546a6" => ToggleTextFrames,
        "868ce347" => FitTextToFrame,
        "140d1632" => InsertPlaceholder,
        "a5f28b87" => CreateEmptyFrame,
        "3f252e79" => LinkFrames,
        "edfe94d6" => UnlinkFrames,
        "1180eeff" => AlignToBaseline,
        "358aec55" => AlignToBaselineGrid,
        "66f8dea5" => ToggleHyphenation,
        "aae2f6e7" => ChangeCaseDialog,
        "3399f1e8" => MakeWebCompatible,
        "f66dcd15" => EncodeText,
        // Table
        "93c9690f" => CreateTable,
        "617aa655" => TableInsertRow(true),
        "f22fa3ac" => TableInsertRow(false),
        "64d4f328" => TableInsertCol(true),
        "376897dc" => TableInsertCol(false),
        "770d3ad4" => TableDeleteRow,
        "5e18515e" => TableDeleteCol,
        "571dc670" => TableDistributeRows,
        "0bea5a18" => TableDistributeCols,
        "c51f4315" => TextToTable,
        "acf9eb1c" => TableToText,
        "936987e1" => TableInsertMany(false),
        "fdb03431" => TableInsertMany(true),
        "eb1a1d4e" => TableSelect(0),
        "148bd9fe" => TableSelect(1),
        "125a4b64" => TableSelect(2),
        "267e44a3" => TableSelect(3),
        "67e492d2" => TableDeleteTable,
        "b6ec9130" => TableMerge,
        "1ed5bebc" => TableUnmerge,
        "457823dd" => TableSplit(false),
        "ad69e855" => TableSplit(true),
        // Object
        "4db7c906" => CreateArrowhead,
        // Outline Pen (F12) and its flyout's No Outline and Hairline Outline
        "516154d3" => OutlinePen,
        "d857a11a" => OutlineWidth(None),
        "1ed72889" => OutlineWidth(Some(0.0)),
        "b88022b5" => CreatePattern,
        "000dfd96" => InsertQrCode,
        "e0680ef2" => InsertBarcode,
        "d83fc5f7" => ValidateBarcode,
        "de75dbaa" => AiGuided(0),
        "6d0581aa" => AiGuided(1),
        "c9bc1a80" => AiGuided(2),
        "628ec417" => AiMode(0),
        "97db8b55" => AiMode(1),
        "9be70ed6" => AiMode(2),
        "0030a325" => SymbolEditMaster,
        "e5efc123" => SymbolFinish,
        "f7eb854d" => SymbolBreakLink,
        "e056e80b" => SymbolUpdateLink,
        "91f8b5a6" => SymbolExportLibrary,
        "f4b09662" => SymmetryCreate,
        "44b09486" => SymmetryEdit,
        "f42cd048" | "7c83f323" => SymmetryFinish,
        "b41c6660" => SymmetryRemove,
        "57bb2190" => SymmetryBreak,
        "89c17669" => PerspectiveDraw,
        "5b693a72" => PerspectiveEdit,
        "77fac1a7" => MoveToPlane(0),
        "5463263a" => MoveToPlane(1),
        "6735e002" => MoveToPlane(2),
        "54bbe0ad" => MoveToPlane(3),
        "f1431290" => MoveToPlane(4),
        "e9b9f841" => InsertObject,
        "ef0ad94d" => RolloverCreate,
        "390eece1" => RolloverExtract,
        "6117e874" => RolloverEdit,
        "de07478c" => RolloverFinish,
        "f6ec3584" => RolloverLivePreview,
        "9361aa58" => RolloverDuplicateState,
        "32d03ba8" => RolloverDeleteState,
        "03c90519" => ShowHotspots,
        // Tools
        "03aa901e" => Options(OptionsPage::App),
        "4086bb65" => Options(OptionsPage::Customization),
        "ca4bbc27" => Options(OptionsPage::Tools),
        "b6feaf73" => Options(OptionsPage::Global),
        "a86b8083" => Options(OptionsPage::Workspaces),
        "7b1320df" => Options(OptionsPage::Document),
        "554e52c9" => SaveSettingsAsDefault,
        "4a47dc43" => ColorManagement,
        "53b9e45b" => ScriptEditor,
        "40b36c1c" => RunScript,
        "41492f5e" => VsEditor,
        "540a110e" => StartRecording,
        "996200ed" => PauseRecording,
        "0816830a" => StopRecording,
        "842265e2" => CancelRecording,
        "b41826d0" => RecordTemporary,
        "47894067" => RunTemporary,
        // Window
        "e61aba16" => NewWindow,
        "928eafdc" => RefreshWindow,
        "ec496913" => CloseWindow,
        "bf83d6e1" => Cascade,
        "4eab79ca" => TileH,
        "25e110b3" => TileV,
        "5255729f" => CombineWindows,
        "51d96b2a" => DockWindow,
        "ba21beb6" => WorkspaceNew,
        "6e59e8ff" => WorkspaceDelete,
        "06ce7cf2" => WorkspaceImport,
        "1e19e3cb" => WorkspaceExport,
        "640e5f03" | "5920bc26" => ButtonSize(Bs::Small),
        "1ffc1d4a" | "2648ad3d" => ButtonSize(Bs::Medium),
        "22b09ada" | "9654ddb1" => ButtonSize(Bs::Large),
        // a command bar's and a toolbar item's Properties…
        "16a15017" => CommandBarsSetup,
        "2b8e8a18" => CommandsSetup,
        "da715991" => ToggleToolbar(Toolbar::MenuBar),
        "44f0fd8e" => ToggleToolbar(Toolbar::StatusBar),
        "e5978681" => ToggleToolbar(Toolbar::Toolbox),
        "6d1e0907" => ToggleToolbar(Toolbar::PropertyBar),
        "f4d3adfa" => LockToolbars,
        // right-click on a toolbar ▸ Customize ▸ <bar> Toolbar / Toolbar Item (#124)
        "7fe3a7a3" => CustomizeBar(crate::customize::BarOp::Reset),
        "e619fc91" => CustomizeBar(crate::customize::BarOp::AddSeparator),
        "0716d25b" => CustomizeBar(crate::customize::BarOp::DeleteItem),
        "03dcd3b8" => CustomizeBar(crate::customize::BarOp::Style(1)),
        "9d3d8a8a" => CustomizeBar(crate::customize::BarOp::Style(2)),
        "7120befc" => CustomizeBar(crate::customize::BarOp::Style(3)),
        "e938cbe4" => CommandsSetup,
        "db73d120" => AddColorsFromSelection,
        "9ba9b3fa" => AddColorsFromDocument,
        "657db7a5" => CreatePaletteFromSelection,
        "e8e254dd" => CreatePaletteFromDocument,
        "f5170164" | "a913d8bf" => OpenPalette,
        "77e6ab5f" => CloseAllPalettes,
        "82f70413" => PaletteEditor,
        // Help
        "ec0ed446" => ProductHelp,
        "ddb24e27" => WelcomeScreen,
        "b03d2cd1" => QuickStart,
        "c2b01f51" => UserGuide,
        "baa45975" => WhatsNew,
        "8d4588fb" => Updates,
        "4216180f" => MessageSettings,
        "9a6bb075" => Feedback,
        "7ba4b84f" => About,
        // Object ▸ Object Styles
        "bef27e74" => NewStyleSetFrom,
        "65d2d634" => ApplyToStyle,
        "9f2770ff" => RevertToStyle,
        "1012a6d6" => BreakStyleLink,
        // Effects ▸ the bitmap effects (their table names the menu items)
        _ => return crate::fx::by_guid(&k).map(|(i, _)| BitmapEffect(i as u8)),
    })
}

fn doc_setting(app: &AnyVectorApp, f: fn(&vector_core::document::DocSettings) -> bool) -> Option<bool> {
    Some(app.doc().map(|d| f(&d.doc.settings)).unwrap_or(false))
}

/// Whether a toolbar is shown.
pub fn toolbar_on(app: &AnyVectorApp, tb: Toolbar) -> bool {
    let s = &app.settings;
    match tb {
        Toolbar::MenuBar => s.show_menu_bar,
        Toolbar::StatusBar => s.show_status_bar,
        Toolbar::Standard => s.show_standard,
        Toolbar::PropertyBar => s.show_property_bar,
        Toolbar::Toolbox => s.show_toolbox,
        _ => s.extra_toolbars.iter().any(|x| x == tb.name()),
    }
}

/// Whether a check or radio item is on.
pub fn checked(app: &AnyVectorApp, id: &str) -> Option<bool> {
    if let Some((_, c)) = crate::propbar::option_state(app, &key(id)) {
        return Some(c);
    }
    match key(id).as_str() {
        // Customize ▸ <bar> Toolbar ▸ Image Only / Caption Only / Caption to Right of Image: the
        // style of the bar right-clicked
        "03dcd3b8" => return Some(crate::customize::context_style_is(app, 1)),
        "9d3d8a8a" => return Some(crate::customize::context_style_is(app, 2)),
        "7120befc" => return Some(crate::customize::context_style_is(app, 3)),
        // Customize ▸ … ▸ Default / Image Only: how AnyVector shows the menu bar and the items
        "ceb5a546" | "084a9500" | "f2e58647" => return Some(true),
        "e1703354" | "416b8926" => return Some(false),
        _ => {}
    }
    // Lock Contents to PowerClip: AnyVector's PowerClip contents always move with the frame
    if key(id) == "8dbba109" {
        return Some(app.doc().is_some_and(|d| matches!(d.selection.as_slice(), [o] if d.doc.find(*o).is_some_and(|o| matches!(o.kind, ObjKind::PowerClip { .. }) && !o.powerclip_unlocked))));
    }
    if let Some(d) = docker(id) {
        return Some(app.dockers.open.contains(&d));
    }
    let tools = crate::tools::item_tools(id);
    if !tools.is_empty() {
        return Some(tools.contains(&app.tool));
    }
    if let Some(t) = tool(id) {
        return Some(app.tool == t);
    }
    match cmd(id)? {
        Cmd::ViewMode(m) => Some(app.doc().map(|d| d.view_mode == m).unwrap_or(false)),
        Cmd::TogglePageBorder => doc_setting(app, |s| s.show_page_border),
        Cmd::ToggleBleed => doc_setting(app, |s| s.show_bleed),
        Cmd::ToggleGrid => doc_setting(app, |s| s.show_grid),
        Cmd::TogglePixelGrid => doc_setting(app, |s| s.pixel_grid),
        Cmd::ToggleRulers => doc_setting(app, |s| s.show_rulers),
        Cmd::ToggleGuidelines => doc_setting(app, |s| s.show_guides),
        Cmd::SnapToGrid => doc_setting(app, |s| s.snap_to_grid),
        Cmd::SnapToGuides => doc_setting(app, |s| s.snap_to_guides),
        Cmd::SnapToObjects => doc_setting(app, |s| s.snap_to_objects),
        Cmd::SnapToPage => doc_setting(app, |s| s.snap_to_page),
        Cmd::SnapOff => doc_setting(app, |s| s.snap_off),
        Cmd::OverprintFill => Some(first_selected(app).is_some_and(|o| o.look().style.overprint_fill)),
        Cmd::OverprintOutline => Some(first_selected(app).is_some_and(|o| o.look().style.overprint_outline)),
        Cmd::OverprintBitmap => Some(first_selected(app).is_some_and(|o| o.look().style.overprint_bitmap)),
        Cmd::ObjectHinting => Some(first_selected(app).is_some_and(|o| o.hinting)),
        Cmd::SnapToPixels => doc_setting(app, |s| s.snap_to_pixels),
        Cmd::SnapToBaseline => doc_setting(app, |s| s.snap_to_baseline),
        Cmd::ToggleMultipageView => doc_setting(app, |s| s.multipage_view),
        Cmd::TogglePrintableArea => doc_setting(app, |s| s.show_printable_area),
        Cmd::ToggleBaselineGrid => doc_setting(app, |s| s.show_baseline_grid),
        Cmd::ToggleProofColors => Some(app.settings.proof_colors),
        Cmd::ToggleSimulateOverprints => Some(app.doc().is_some_and(|d| d.simulate_overprint)),
        Cmd::ToggleRasterizeEffects => Some(app.settings.rasterize_complex_effects),
        Cmd::ToggleAlignmentGuides => Some(app.settings.live_guides),
        Cmd::ToggleDynamicGuides => Some(app.settings.dynamic_guides),
        Cmd::ToggleDocNavigator => Some(app.settings.show_doc_navigator),
        Cmd::ToggleScrollbars => Some(app.settings.show_scrollbars),
        Cmd::ButtonSize(b) => Some(app.settings.button_size == b),
        Cmd::Node(No::Elastic) => Some(app.ts.elastic),
        Cmd::Node(No::Close) => Some(selected_path(app).is_some_and(|p| !p.subpaths.is_empty() && p.subpaths.iter().all(|s| s.closed))),
        Cmd::ToggleToolbar(tb) => Some(toolbar_on(app, tb)),
        Cmd::LockToolbars => Some(app.settings.lock_toolbars),
        Cmd::PauseRecording => Some(app.recording.as_ref().map(|r| r.paused).unwrap_or(false)),
        Cmd::RolloverLivePreview => Some(app.rollover_live),
        Cmd::ShowHotspots => Some(app.settings.show_hotspots),
        Cmd::ToggleNonPrinting => Some(app.settings.show_nonprinting),
        Cmd::ToggleTextFrames => Some(app.settings.show_text_frames),
        Cmd::ToggleHyphenation => Some(app.doc().is_some() && crate::dialogs::text::first_text(app).hyphenate),
        Cmd::AlignToBaselineGrid => Some(app.doc().is_some() && crate::dialogs::text::first_text(app).align_grid),
        Cmd::MakeWebCompatible => Some(app.doc().is_some() && crate::dialogs::text::first_text(app).web),
        // Bitmaps ▸ Mode: the mode of the selected bitmap; Inflate Bitmap ▸ Auto Inflate
        Cmd::BitmapMode(m) => Some(crate::dialogs::bitmaps::selected_mode(app) == Some(m)),
        Cmd::AutoInflateBitmap => Some(app.doc().is_some_and(|d| !d.doc.bitmap_no_inflate)),
        _ => None,
    }
}

/// Enabled state that depends on more than the selection type: undo history, clipboard,
/// page count, recording state, and so on. `None` keeps the reference state.
pub fn enabled(app: &AnyVectorApp, id: &str) -> Option<bool> {
    let d = app.doc();
    let pages = d.map(|d| d.doc.pages.len()).unwrap_or(0);
    let sel = d.map(|d| d.selection.len()).unwrap_or(0);
    let rec = app.recording.is_some();
    let one = d.and_then(|d| match d.selection.as_slice() {
        [o] => d.doc.find(*o),
        _ => None,
    });
    let one_is = |f: fn(&ObjKind) -> bool| one.is_some_and(|o| f(&o.kind));
    if let Some((e, _)) = crate::propbar::option_state(app, &key(id)) {
        return Some(e);
    }
    // items that are no command of their own, or whose state is not the command's
    match key(id).as_str() {
        // Object ▸ Object Styles
        "bef27e74" => return Some(sel > 0),
        "65d2d634" | "9f2770ff" | "1012a6d6" => return Some(crate::dockers::ostyles::linked_style(app).is_some()),
        // PowerClip ▸ Fit Contents, Lock Contents to PowerClip, Extract Contents, Edit PowerClip
        "54edcee2" | "8dbba109" | "cc640243" | "05fba88b" | "7dcf4624" | "02afe656" | "38eae9c9" | "3e2c1035" => return Some(one_is(|k| matches!(k, ObjKind::PowerClip { .. }))),
        // Hide ▸ Show: hidden objects in the selection
        "3cc3c766" => return Some(d.is_some_and(|d| d.doc.find_all(&d.selection).iter().any(|o| !o.visible))),
        // Finish Editing PowerClip (the right-click and the toolbar ones)
        "41bc2824" | "e1250b38" => return Some(d.is_some_and(|d| !d.focus.is_empty() && d.symbol_edit.is_none() && d.rollover_edit.is_none())),
        // Pixel Grid and Snap To ▸ Pixels work in Pixels view only
        "d8a11743" | "6649a781" => return Some(d.is_some_and(|d| d.view_mode == Vm::Pixels)),
        // Align to Baseline Grid: paragraph text and tables
        "358aec55" => return Some(d.is_some() && sel == 0 || one_is(|k| matches!(k, ObjKind::Table(_)) || matches!(k, ObjKind::Text(t) if matches!(t.kind, vector_core::text::TextKind::Paragraph { .. })))),
        // Insert Placeholder Text: tables and empty paragraph frames
        "140d1632" => return Some(one_is(|k| matches!(k, ObjKind::Table(_)) || matches!(k, ObjKind::Text(t) if matches!(t.kind, vector_core::text::TextKind::Paragraph { .. }) && t.char_count() == 0))),
        // Wrap Paragraph Text, Wrap Connector Line: not for dimension lines
        "f5698581" | "d484d3e2" if one_is(|k| matches!(k, ObjKind::Dimension(_))) => return Some(false),
        // PowerClip Inside…: needs another object to be the container
        "5c7f5320" | "56c98bdd" => return Some(sel > 0 && d.is_some_and(|d| {
            let sel_set: std::collections::HashSet<_> = d.selection.iter().copied().collect();
            d.doc.pages.get(d.page).into_iter().flat_map(|p| p.layers.iter()).flat_map(|l| l.objects.iter()).any(|o| !sel_set.contains(&o.id))
        })),
        _ => {}
    }
    Some(match cmd(id)? {
        // it also shows and stops the job on its way
        Cmd::SendToCutter => d.is_some() || app.dialogs.cutter.sending.is_some(),
        Cmd::Undo => d.is_some_and(|d| d.history.can_undo()),
        Cmd::WorkspaceDelete => crate::workspaces::is_custom(&app.settings, &app.settings.workspace),
        Cmd::Redo => d.is_some_and(|d| d.history.can_redo()),
        Cmd::Repeat => d.is_some() && app.last_cmd.is_some(),
        Cmd::Revert => d.is_some_and(|d| d.history.is_modified() && d.path.is_some()),
        // about the whole drawing: it needs objects, not a selection. The data was read in an empty drawing for "nothing
        // selected" and has them off there (#192)
        Cmd::Print | Cmd::PrintPreview | Cmd::PublishPdf | Cmd::Export | Cmd::ExportForOffice | Cmd::ExportForWeb | Cmd::ExportForWordPress
        | Cmd::SelectAll | Cmd::SelectAllText | Cmd::ZoomToAll | Cmd::CreatePaletteFromDocument | Cmd::AddColorsFromDocument
            if d.is_some_and(|d| d.doc.pages.iter().any(|p| p.all_objects().next().is_some())) =>
        {
            true
        }
        Cmd::Paste | Cmd::PasteSpecial | Cmd::PasteInView => d.is_some() && (!app.clip.objects.is_empty() || crate::exec::system_clipboard_has_content()),
        Cmd::BringIntoFocus | Cmd::PreviewSelectedOnly => sel > 0,
        Cmd::ExitFocusMode => d.is_some_and(|d| !d.focus.is_empty()),
        Cmd::CopyPropertiesFrom => sel > 0,
        Cmd::Save => d.is_some_and(|d| d.history.is_modified() || d.path.is_none()),
        Cmd::ZoomToSelected => sel > 0,
        Cmd::Cut | Cmd::Copy => sel > 0,
        Cmd::Delete => sel > 0 || d.is_some_and(crate::guides::unlocked),
        Cmd::SelectAllGuides => d.is_some_and(|d| crate::guides::all(d).next().is_some()),
        Cmd::Lock if sel == 0 => d.is_some_and(crate::guides::unlocked),
        Cmd::Unlock => d.is_some_and(|d| d.doc.find_all(&d.selection).iter().any(|o| o.locked) || crate::guides::selected(d).iter().any(|(_, g)| g.locked)),
        Cmd::DeletePage | Cmd::DeletePageNow | Cmd::GoToPage => pages > 1,
        // Merge: a block of more than one cell; Unmerge: merged cells in the block; Split: one cell
        Cmd::TableMerge => crate::dialogs::table::selected_range(app).is_some_and(|(t, g)| t.anchors_in(g).len() > 1),
        Cmd::TableUnmerge => crate::dialogs::table::selected_range(app).is_some_and(|(t, g)| t.anchors_in(g).iter().any(|(r, c)| t.cell(*r, *c).rspan > 1 || t.cell(*r, *c).cspan > 1)),
        Cmd::TableSplit(_) => crate::dialogs::table::selected_range(app).is_some_and(|(t, g)| t.anchors_in(g).len() == 1),
        Cmd::TableSelect(_) => crate::dialogs::table::selected_range(app).is_some(),
        Cmd::TextToTable => one_is(|k| matches!(k, ObjKind::Text(_))),
        Cmd::TableToText | Cmd::TableDeleteTable => one_is(|k| matches!(k, ObjKind::Table(_))),
        // Object
        Cmd::CreateArrowhead => one.is_some_and(|o| o.bounds().width() > 0.0) && !one_is(|k| matches!(k, ObjKind::Image(_) | ObjKind::Table(_))),
        Cmd::CreatePattern | Cmd::InsertQrCode | Cmd::InsertBarcode => d.is_some(),
        Cmd::OutlinePen | Cmd::OutlineWidth(_) => d.is_some(),
        Cmd::ValidateBarcode => d.is_some_and(|d| d.doc.find_all(&d.selection).into_iter().any(|o| matches!(o.special, Some(vector_core::codes::Special::Barcode { .. })))),
        Cmd::AiGuided(_) => sel > 0,
        // Text
        Cmd::TextTabs | Cmd::TextColumns | Cmd::TextBullets | Cmd::TextDropCap | Cmd::ToggleHyphenation => d.is_some() && !one_is(is_artistic),
        Cmd::TextStatistics | Cmd::CustomHyphens | Cmd::ToggleNonPrinting | Cmd::ToggleTextFrames | Cmd::WritingTools(2) | Cmd::QuickCorrect | Cmd::WritingToolsSettings => d.is_some(),
        Cmd::InsertFormatCode(_) => d.is_some_and(|d| d.text_edit.is_some()),
        Cmd::EditText | Cmd::TextLanguage | Cmd::ChangeCaseDialog | Cmd::EncodeText => text_or_table(app),
        Cmd::WritingTools(_) => text_or_table(app) || one_is(|k| matches!(k, ObjKind::Dimension(_))),
        Cmd::FitTextToFrame => one_is(|k| matches!(k, ObjKind::Table(_)) || is_paragraph(k)),
        Cmd::MakeWebCompatible => one_is(is_paragraph) || d.is_some_and(|d| d.text_edit.as_ref().is_some_and(|te| d.doc.find(te.obj).is_some_and(|o| is_paragraph(&o.kind)))),
        Cmd::CreateEmptyFrame => one_is(|k| matches!(k, ObjKind::Rect(_) | ObjKind::Ellipse(_) | ObjKind::Polygon(_) | ObjKind::Path(_) | ObjKind::PowerClip { .. })),
        Cmd::LinkFrames => d.is_some_and(|d| {
            let objs: Vec<_> = d.doc.find_all(&d.selection);
            objs.len() >= 2 && objs.iter().all(|o| is_paragraph(&o.kind)) && objs.iter().skip(1).all(|o| matches!(&o.kind, ObjKind::Text(t) if t.link_prev.is_none()))
        }),
        Cmd::UnlinkFrames => d.is_some_and(|d| d.doc.find_all(&d.selection).into_iter().any(|o| matches!(&o.kind, ObjKind::Text(t) if t.link_next.is_some() || t.link_prev.is_some()))),
        Cmd::AlignToBaseline => one_is(|k| matches!(k, ObjKind::Text(_))),
        Cmd::SymbolEditMaster => d.is_some_and(|d| d.symbol_edit.is_none()) && crate::dialogs::object::selected_symbol(app).is_some(),
        Cmd::SymbolFinish => d.is_some_and(|d| d.symbol_edit.is_some()),
        Cmd::SymmetryCreate => d.is_some_and(|d| d.symmetry_edit.is_none() && d.persp_edit.is_none()) && !one.is_some_and(crate::dialogs::symmetry::is_symmetry),
        Cmd::SymmetryEdit | Cmd::SymmetryBreak => d.is_some_and(|d| d.symmetry_edit.is_none()) && crate::dialogs::symmetry::selected_symmetry(app).is_some(),
        Cmd::SymmetryFinish => d.is_some_and(|d| d.symmetry_edit.is_some()),
        Cmd::SymmetryRemove => d.is_some_and(|d| d.symmetry_edit.is_some()) || crate::dialogs::symmetry::selected_symmetry(app).is_some(),
        Cmd::PerspectiveDraw => d.is_some_and(|d| d.persp_edit.is_none() && d.symmetry_edit.is_none()),
        Cmd::PerspectiveEdit => d.is_some_and(|d| d.persp_edit.is_none()) && crate::dialogs::symmetry::selected_perspective(app).is_some(),
        Cmd::PerspectiveFinish => d.is_some_and(|d| d.persp_edit.is_some()),
        Cmd::MoveToPlane(p) => d.is_some_and(|d| d.persp_edit.as_ref().is_some_and(|pe| p != 4 || pe.kind == 0) && !d.selection.is_empty()),
        Cmd::InsertObject => true,
        Cmd::OleOpen => one.is_some_and(|o| matches!(o.special, Some(vector_core::codes::Special::Ole { .. }))),
        Cmd::SymbolBreakLink | Cmd::SymbolUpdateLink => crate::dialogs::object::symbol_linked(app),
        Cmd::SymbolExportLibrary => d.is_some_and(|d| !d.doc.symbols.is_empty()),
        Cmd::RolloverCreate => sel > 0 && !one.is_some_and(crate::dialogs::object::is_rollover) && d.is_some_and(|d| d.rollover_edit.is_none()),
        Cmd::RolloverExtract => d.is_some_and(|d| d.rollover_edit.is_none()) && crate::dialogs::object::selected_rollover(app).is_some(),
        Cmd::RolloverEdit => d.is_some_and(|d| d.rollover_edit.is_none()) && crate::dialogs::object::selected_rollover(app).is_some(),
        Cmd::RolloverFinish => d.is_some_and(|d| d.rollover_edit.is_some()),
        Cmd::RolloverLivePreview => d.is_some(),
        Cmd::RolloverDuplicateState => crate::dialogs::object::active_state(app).is_some_and(|s| s > 0),
        Cmd::RolloverDeleteState => crate::dialogs::object::active_state(app).is_some(),
        Cmd::InsertPageNumber(3) => pages > 1,
        Cmd::Group | Cmd::Combine => sel > 1,
        // an object with a contour (it breaks off, #183), an extrusion (#184) or a shadow (#105), a
        // curve with several subpaths, text or a blend
        Cmd::BreakApart => d.is_some_and(|d| d.doc.find_all(&d.selection).into_iter().any(|o| vector_core::contour::separable(o) || vector_core::extrude::separable(o) || !vector_core::ops::drawn_shadows(o).is_empty() || match &o.kind {
            ObjKind::Path(p) => p.subpaths.len() > 1,
            // text that has more than one line, word or character to split into (warped text still
            // breaks into curves)
            ObjKind::Text(t) => o.effects.warps_geometry() || vector_core::ops::next_text_break(t).is_some(),
            ObjKind::Blend(_) => true,
            // into its lines and its value (#179)
            ObjKind::Dimension(_) => true,
            _ => false,
        })),
        // Order: what can still change the place of the selection among the objects it is with (#185)
        Cmd::Order(o) => d.is_some_and(|d| vector_core::ops::can_reorder(&d.doc, &d.selection, o)),
        Cmd::ReverseOrder => d.is_some_and(|d| vector_core::ops::can_reverse(&d.doc, &d.selection)),
        Cmd::OrderInFrontOf | Cmd::OrderBehind => d.is_some_and(|d| vector_core::ops::can_place(&d.doc, &d.selection)),
        Cmd::StartRecording => d.is_some() && !rec,
        Cmd::PauseRecording | Cmd::StopRecording | Cmd::CancelRecording => rec,
        // (one object; in a drawing of several pages the data has it on with nothing selected)
        Cmd::AddPerspective if one.is_none() => false,
        // (the data has it always gray, #189)
        Cmd::ClearEffect => d.is_some_and(crate::tools::perspective::effect_selected),
        // an object of the page that isn't selected has the perspective to copy
        Cmd::CopyEffectFrom(0) => sel > 0 && d.is_some_and(crate::tools::perspective::another_has_one),
        Cmd::RunTemporary => d.is_some() && !app.temp_script.is_empty(),
        Cmd::WelcomeScreen | Cmd::About | Cmd::Feedback => true,
        Cmd::ViewMode(crate::docview::ViewMode::PatternPreview) => d.is_some_and(|d| d.pattern.is_some()),
        Cmd::ToggleView => d.is_some(),
        // two objects have nothing between them
        Cmd::Distribute(_) => sel > 2,
        Cmd::QuickDimensions => d.is_some_and(|d| d.doc.find_all(&d.selection).into_iter().any(crate::tools::dimension::measurable)),
        Cmd::DivideRectangle => crate::dialogs::divide::rectangle(app).is_some(),
        Cmd::Node(op) => node_enabled(app, op),
        Cmd::PrintMergeEdit => d.is_some_and(|d| d.doc.print_merge.is_some()),
        // Bitmaps
        Cmd::RepeatLastTrace | Cmd::OpenLastTraceSettings => one_is(|k| matches!(k, ObjKind::Image(_))) && app.dialogs.bm.last_trace.is_some(),
        Cmd::CropBitmap => sel == 1 && crate::dialogs::bitmaps::is_cropped(app),
        Cmd::BitmapBreakLink | Cmd::BitmapUpdateLink => sel == 1 && crate::dialogs::bitmaps::link_of(app).is_some(),
        Cmd::BitmapMode(m) => sel == 1 && crate::dialogs::bitmaps::selected_mode(app).is_some_and(|c| c != m),
        Cmd::AutoInflateBitmap => d.is_some(),
        Cmd::PrintMergePerform | Cmd::PrintMergeNewDoc => d.is_some_and(|d| d.doc.print_merge.as_ref().is_some_and(|m| m.records.iter().any(|r| r.selected))),
        _ => return None,
    })
}

fn is_artistic(k: &ObjKind) -> bool {
    matches!(k, ObjKind::Text(t) if t.kind == vector_core::text::TextKind::Artistic)
}

fn is_paragraph(k: &ObjKind) -> bool {
    matches!(k, ObjKind::Text(t) if matches!(t.kind, vector_core::text::TextKind::Paragraph { .. }))
}

/// One text or table selected, or text being edited.
fn text_or_table(app: &AnyVectorApp) -> bool {
    app.doc().is_some_and(|d| {
        d.text_edit.is_some()
            || match d.selection.as_slice() {
                [o] => d.doc.find(*o).is_some_and(|o| matches!(o.kind, ObjKind::Text(_) | ObjKind::Table(_))),
                _ => false,
            }
    })
}

/// The first selected object.
fn first_selected(app: &AnyVectorApp) -> Option<&vector_core::Object> {
    let d = app.doc()?;
    d.doc.find(*d.selection.first()?)
}

/// The one curve selected, if that is the selection (not in a perspective: its nodes can't be
/// edited there).
fn selected_path(app: &AnyVectorApp) -> Option<&vector_core::path::NodePath> {
    let d = app.doc()?;
    match d.selection.as_slice() {
        [o] => match &d.doc.find(*o).filter(|o| o.perspective_map().is_none())?.kind {
            ObjKind::Path(p) => Some(p),
            _ => None,
        },
        _ => None,
    }
}

/// Whether a node command applies to the selected nodes. To Line and To Curve act on the segment
/// that leaves a node, as AnyVector's Shape tool does.
fn node_enabled(app: &AnyVectorApp, op: No) -> bool {
    use vector_core::path::NodeKind;
    let (Some(d), Some(path)) = (app.doc(), selected_path(app)) else {
        return op == No::Elastic;
    };
    let mut nodes: Vec<(usize, usize)> = d.node_sel.iter().filter(|(id, ..)| d.selection.first() == Some(id)).map(|(_, s, n)| (*s, *n)).collect();
    let node = |s: usize, n: usize| path.subpaths.get(s).and_then(|sp| sp.nodes.get(n));
    // the segment leaving a node is a line (None: the last node of an open subpath has none)
    let line_out = |s: usize, n: usize| path.subpaths.get(s).filter(|sp| sp.closed || n + 1 < sp.nodes.len()).and_then(|sp| sp.nodes.get(n)).map(|x| x.line_out);
    let open_end = |s: usize, n: usize| path.subpaths.get(s).is_some_and(|sp| !sp.closed && (n == 0 || n + 1 == sp.nodes.len()));
    // no node selected: the segment clicked (#122) — Add and Delete act on it, the rest on its nodes
    if nodes.is_empty() {
        if let Some((_, si, seg)) = crate::tools::selected_segment(d).filter(|(id, ..)| d.selection.first() == Some(id)) {
            match op {
                No::Add | No::Delete => return true,
                No::ToLine => return line_out(si, seg) == Some(false),
                No::ToCurve => return line_out(si, seg) == Some(true),
                _ => nodes = path.segment_nodes(si, seg).map(|(a, b)| vec![a, b]).unwrap_or_default(),
            }
        }
    }
    let kind_is_not = |k: NodeKind| nodes.iter().any(|&(s, n)| node(s, n).is_some_and(|x| x.kind != k));
    match op {
        No::Reverse | No::Close | No::Reduce | No::SelectAll | No::Elastic => true,
        No::Join => nodes.len() == 2 && nodes.iter().all(|&(s, n)| open_end(s, n)),
        No::ToLine => nodes.iter().any(|&(s, n)| line_out(s, n) == Some(false)),
        No::ToCurve => nodes.iter().any(|&(s, n)| line_out(s, n) == Some(true)),
        No::Cusp => kind_is_not(NodeKind::Cusp),
        No::Smooth => kind_is_not(NodeKind::Smooth),
        No::Symmetric => kind_is_not(NodeKind::Symmetric),
        No::Extract => !nodes.is_empty() && path.subpaths.len() > 1,
        No::Add | No::Delete | No::Break | No::ExtendClose => !nodes.is_empty(),
    }
}

/// The menu caption of a command, without mnemonic or trailing dots ("Duplicate").
pub fn label_of(c: Cmd) -> Option<String> {
    let it = super::bars().iter().flat_map(|b| b.items.iter()).find(|it| !it.text.is_empty() && cmd(it.id) == Some(c))?;
    Some(super::plain(it.text).trim_end_matches('.').trim_end_matches('…').to_string())
}

/// Captions set from the document: `%s` filled in ("Undo Delete"), and the ones the reference
/// words after the selection ("Convert To Paragraph Text").
/// Whether an item with the run-time visibility flag shows now.
pub fn visible(app: &AnyVectorApp, id: &str) -> bool {
    match cmd(id) {
        // View ▸ Pattern Preview: in pattern documents
        Some(Cmd::ViewMode(crate::docview::ViewMode::PatternPreview)) => app.doc().is_some_and(|d| d.pattern.is_some()),
        _ => true,
    }
}

pub fn caption(app: &AnyVectorApp, it: &super::Item) -> Option<String> {
    let d = app.doc();
    let one = d.and_then(|d| match d.selection.as_slice() {
        [o] => d.doc.find(*o),
        _ => None,
    });
    match key(it.id).as_str() {
        // Object ▸ Clear Effect: names what it clears
        "22019134" if d.is_some_and(crate::tools::perspective::selected) => return Some("Clea&r Perspective".into()),
        "22019134" if one.is_some_and(|o| matches!(o.kind, ObjKind::Blend(_))) => return Some("Clea&r Blend".into()),
        // Text ▸ Convert
        "ce76dbb0" => {
            return match one.map(|o| &o.kind) {
                Some(ObjKind::Text(t)) => Some(match t.kind {
                    vector_core::text::TextKind::Artistic => "Con&vert To Paragraph Text".into(),
                    vector_core::text::TextKind::Paragraph { .. } => "Con&vert To Artistic Text".into(),
                }),
                _ => None,
            }
        }
        // Break Apart: a dimension line breaks apart into its lines and text
        "4cc429f8" if one.is_some_and(|o| matches!(o.kind, ObjKind::Dimension(_))) => return Some("&Break Dimension Apart".into()),
        // an extrusion (#184) and a contour (#183) go first
        "4cc429f8" if one.is_some_and(vector_core::extrude::separable) => return Some("&Break Extrude Group Apart".into()),
        "4cc429f8" if one.is_some_and(vector_core::contour::separable) => return Some("&Break Contour Apart".into()),
        "4cc429f8" if one.is_some_and(|o| matches!(o.kind, ObjKind::Blend(_)) && vector_core::ops::drawn_shadows(o).is_empty()) => return Some("Break Blend Group Apart".into()),
        _ => {}
    }
    if !it.text.contains("%s") {
        return None;
    }
    let what = match cmd(it.id) {
        Some(Cmd::Undo) => d.and_then(|d| d.history.undo_labels().first().cloned()),
        Some(Cmd::Redo) => d.and_then(|d| d.history.redo_labels().first().cloned()),
        Some(Cmd::Repeat) => app.last_cmd.and_then(label_of),
        _ => None,
    };
    Some(it.text.replace("%s", what.as_deref().unwrap_or("")).trim_end().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bound_ids_exist() {
        // every command binding names an item that is in the data
        for b in super::super::bars() {
            for it in b.items {
                let _ = cmd(it.id);
            }
        }
        assert_eq!(cmd("0c63f985"), Some(Cmd::New));
        assert_eq!(cmd("775f7592"), Some(Cmd::ExportForOffice));
    }

    /// Writes `target/unbound.txt`: every menu item (by menu path) that has no command yet.
    /// Run with `cargo test -p anyvector unbound_report -- --ignored`.
    #[test]
    #[ignore]
    fn unbound_report() {
        use super::super::{bar, bar_named, plain, Kind, NO_SUB};
        fn walk(b: u16, path: &str, out: &mut Vec<String>, depth: usize) {
            let Some(bar) = bar(b) else { return };
            for it in bar.items {
                let name = format!("{path} > {}", plain(super::super::label(it)));
                match it.kind {
                    Kind::Separator | Kind::Placeholder => {}
                    Kind::Flyout | Kind::ButtonFlyout if it.sub != NO_SUB && depth < 4 => walk(it.sub, &name, out, depth + 1),
                    _ if cmd(it.id).is_none() => out.push(format!("{name}	{}", it.id)),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        let (menu, _) = bar_named("Menu Bar").unwrap();
        for it in bar(menu).unwrap().items {
            walk(it.sub, &plain(it.text), &mut out, 0);
        }
        let n = out.len();
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/unbound.txt"), out.join("
") + "
").unwrap();
        println!("{n} menu items without a command");
    }
}
