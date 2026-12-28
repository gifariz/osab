import { DivideAreasDialog, MergeFloorAreasDialog } from "./AreaEditDialogs";
import { DivideFramesDialog } from "./FrameEditDialogs";
import { SnapOptionsDialog } from "./SnapDialog";
import { WindowContext } from "../Dialog";
import type { DialogName } from "../../state/store";
import { NewModelDialog } from "./NewModelDialog";
import { StoryGridDialog } from "./StoryGridDialog";
import { ObjectPropsDialog } from "./ObjectPropsDialog";
import { AssignLoadSetDialog, LoadSetsDialog } from "./LoadSetDialogs";
import { LinkPropertiesDialog } from "./LinkDialogs";
import { AreaHingesDialog, FrameHingesDialog, HingeInspectDialog, HingePropertiesDialog } from "./HingeDialogs";
import { ToolbarsDialog } from "./ToolbarsDialog";
import { useStore } from "../../state/store";
import {
  AreaAssignDialog,
  AreaLoadsDialog,
  AreaSectionsDialog,
} from "./AreaDialogs";
import { CombinationsDialog } from "./CombinationsDialog";
import { MoveDialog, ReplicateDialog } from "./EditDialogs";
import { DownloadDialog, ExamplesDialog, WelcomeDialog } from "./DemoDialogs";
import { ExportReportDialog, ExportTextDialog, ImportReportDialog } from "./ConvertDialogs";
import {
  FrameAssignDialog,
  FrameLoadsDialog,
  JointLoadsDialog,
  RestraintsDialog,
  SpringsDialog,
} from "./AssignDialogs";
import { MaterialsDialog, SectionsDialog } from "./DefineDialogs";
import {
  LoadCasesDialog,
  LoadPatternsDialog,
  ShowLoadsDialog,
} from "./LoadPatternDialogs";
import {
  AboutDialog,
  AnalysisMessagesDialog,
  RunLogDialog,
  AnalysisOptionsDialog,
  CheckDialog,
  JointCoordsDialog,
  PreferencesDialog,
  RunCasesDialog,
} from "./ModelDialogs";
import {
  AngleLimitsDialog,
  AreaMeshDialog,
  OtherOptionsDialog,
  FloorMeshingDialog,
  MeshSettingsDialog,
  SelectTypeDialog,
  SpecialJointDialog,
} from "./MeshDialogs";
import { DisplayOptionsDialog } from "./DisplayOptionsDialog";
import { AssignSpringDialog, SpringPropsDialog } from "./SpringDialogs";
import { AreaInsertionDialog, FrameInsertionDialog } from "./InsertionDialogs";
import { AreaModifiersDialog, FrameModifiersDialog } from "./ModifierDialogs";
import { AssignDiaphragmDialog, DiaphragmsDialog } from "./DiaphragmDialogs";
import { JointMassesDialog, PDeltaDialog } from "./ModalDialogs";
import { MassSourcesDialog } from "./CaseSetForms";
import { MonitorsDialog } from "./MonitorDialogs";
import { PushoverCurveDialog } from "./PushoverCurveDialog";
import { TimeFunctionsDialog } from "./TimeFunctionDialogs";
import { GroundMotionsDialog, RecordSetsDialog } from "./GroundMotionDialogs";
import { AcceptanceDialog } from "./AcceptanceDialog";
import { CrackingDialog, ObjectCrackingDialog } from "./CrackingDialogs";
import { OutputStationsDialog } from "./OutputStationsDialog";
import { OffsetsDialog } from "./OffsetsDialog";
import { ReleasesDialog } from "./ReleasesDialog";
import { SpectrumFunctionsDialog } from "./SpectrumDialogs";
import { TablesDialog } from "./TablesDialog";
import { GroupsDialog } from "./GroupsDialog";
import { WallLabelsDialog } from "./WallLabelsDialog";
import { ExportAnimationDialog } from "./ExportAnimationDialog";
import { FrameDiagramDialog } from "./FrameDiagramDialog";

/** Shows the open windows, the one used last on top. */
export function Dialogs() {
  const windows = useStore((s) => s.windows);
  return (
    <>
      {/* In the order they were opened (moving a window in the page would end a drag on it); the one used last is
          in front by its stacking order. */}
      {[...windows]
        .sort((a, b) => a.seq - b.seq)
        .map((w) => (
          <WindowContext.Provider
            key={w.name}
            value={{ name: w.name, item: w.item, z: windows.indexOf(w) }}
          >
            {windowFor(w.name)}
          </WindowContext.Provider>
        ))}
    </>
  );
}

/** The window of a dialog name. */
function windowFor(dialog: DialogName) {
  switch (dialog) {
    case "new":
      return <NewModelDialog />;
    case "grid":
      return <StoryGridDialog />;
    case "storyData":
      return <StoryGridDialog />;
    case "jointCoords":
      return <JointCoordsDialog />;
    case "materials":
      return <MaterialsDialog />;
    case "sections":
      return <SectionsDialog />;
    case "patterns":
      return <LoadPatternsDialog />;
    case "cases":
      return <LoadCasesDialog />;
    case "combos":
      return <CombinationsDialog />;
    case "restraints":
      return <RestraintsDialog />;
    case "springs":
      return <SpringsDialog />;
    case "jointLoads":
      return <JointLoadsDialog />;
    case "frameLoads":
      return <FrameLoadsDialog />;
    case "frameAssign":
      return <FrameAssignDialog />;
    case "frameModifiers":
      return <FrameModifiersDialog />;
    case "frameReleases":
      return <ReleasesDialog />;
    case "frameHinges":
      return <FrameHingesDialog />;
    case "areaHinges":
      return <AreaHingesDialog />;
    case "hingeInspect":
      return <HingeInspectDialog />;
    case "frameOffsets":
      return <OffsetsDialog />;
    case "frameInsertion":
      return <FrameInsertionDialog />;
    case "areaInsertion":
      return <AreaInsertionDialog />;
    case "diaphragms":
      return <DiaphragmsDialog />;
    case "assignDiaphragm":
      return <AssignDiaphragmDialog />;
    case "jointMasses":
      return <JointMassesDialog />;
    case "spectrumFunctions":
      return <SpectrumFunctionsDialog />;
    case "massSources":
      return <MassSourcesDialog />;
    case "monitors":
      return <MonitorsDialog />;
    case "pushoverCurve":
      return <PushoverCurveDialog />;
    case "histories":
      return <PushoverCurveDialog mode="histories" />;
    case "exportAnimation":
      return <ExportAnimationDialog />;
    case "frameDiagram":
      return <FrameDiagramDialog />;
    case "timeFunctions":
      return <TimeFunctionsDialog />;
    case "groundMotions":
      return <GroundMotionsDialog />;
    case "recordSets":
      return <RecordSetsDialog />;
    case "acceptance":
      return <AcceptanceDialog />;
    case "pDelta":
      return <PDeltaDialog />;
    case "cracking":
      return <CrackingDialog />;
    case "objectCracking":
      return <ObjectCrackingDialog />;
    case "frameOutputStations":
      return <OutputStationsDialog />;
    case "loadSets":
      return <LoadSetsDialog />;
    case "assignLoadSet":
      return <AssignLoadSetDialog />;
    case "objectProps":
      return <ObjectPropsDialog />;
    case "snapOptions":
      return <SnapOptionsDialog />;
    case "areaModifiers":
      return <AreaModifiersDialog />;
    case "areaSections":
      return <AreaSectionsDialog />;
    case "areaAssign":
      return <AreaAssignDialog />;
    case "areaLoads":
      return <AreaLoadsDialog />;
    case "divideFrames":
      return <DivideFramesDialog />;
    case "divideAreas":
      return <DivideAreasDialog />;
    case "mergeFloorAreas":
      return <MergeFloorAreasDialog />;
    case "tables":
      return <TablesDialog />;
    case "check":
      return <CheckDialog />;
    case "analysisMessages":
      return <AnalysisMessagesDialog />;
    case "runLog":
      return <RunLogDialog />;
    case "about":
      return <AboutDialog />;
    case "examples":
      return <ExamplesDialog />;
    case "importReport":
      return <ImportReportDialog />;
    case "exportText":
      return <ExportTextDialog />;
    case "exportReport":
      return <ExportReportDialog />;
    case "welcome":
      return <WelcomeDialog />;
    case "download":
      return <DownloadDialog />;
    case "preferences":
      return <PreferencesDialog />;
    case "analysisOptions":
      return <AnalysisOptionsDialog />;
    case "runCases":
      return <RunCasesDialog />;
    case "groups":
      return <GroupsDialog />;
    case "pierLabels":
      return <WallLabelsDialog kind="pier" />;
    case "spandrelLabels":
      return <WallLabelsDialog kind="spandrel" />;
    case "meshSettings":
      return <MeshSettingsDialog />;
    case "angleLimits":
      return <AngleLimitsDialog />;
    case "otherOptions":
      return <OtherOptionsDialog />;
    case "areaMesh":
      return <AreaMeshDialog />;
    case "floorMeshing":
      return <FloorMeshingDialog />;
    case "lineSpringProps":
      return <SpringPropsDialog kind="line" />;
    case "linkProps":
      return <LinkPropertiesDialog />;
    case "hingeProps":
      return <HingePropertiesDialog />;
    case "toolbars":
      return <ToolbarsDialog />;
    case "areaSpringProps":
      return <SpringPropsDialog kind="area" />;
    case "lineSprings":
      return <AssignSpringDialog kind="line" />;
    case "areaSprings":
      return <AssignSpringDialog kind="area" />;
    case "specialJoint":
      return <SpecialJointDialog />;
    case "move":
      return <MoveDialog />;
    case "replicate":
      return <ReplicateDialog />;
    case "selectType":
      return <SelectTypeDialog />;
    case "displayOptions":
      return <DisplayOptionsDialog />;
    case "showLoads":
      return <ShowLoadsDialog />;
    default:
      return null;
  }
}
