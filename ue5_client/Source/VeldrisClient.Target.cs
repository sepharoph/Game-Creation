// Copyright Veldris Open Forge. MIT License.

using UnrealBuildTool;
using System.Collections.Generic;

public class VeldrisClientTarget : TargetRules
{
	public VeldrisClientTarget(TargetInfo Target) : base(Target)
	{
		Type = TargetType.Game;
		DefaultBuildSettings = BuildSettingsVersion.V5;
		IncludeOrderVersion = EngineIncludeOrderVersion.Unreal5_5;
		ExtraModuleNames.Add("VeldrisClient");
	}
}
