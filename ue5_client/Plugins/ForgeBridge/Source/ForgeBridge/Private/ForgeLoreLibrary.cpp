// Copyright Veldris Open Forge. MIT License.

#include "ForgeLoreLibrary.h"
#include "ForgeBridgeModule.h"

#include "Containers/Set.h"
#include "Dom/JsonObject.h"
#include "Dom/JsonValue.h"
#include "HAL/FileManager.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"

TArray<FForgeLoreBook> UForgeLoreLibrary::CachedBooks;
FString UForgeLoreLibrary::CachedSourcePath;

FString UForgeLoreLibrary::ResolveLoreBookFilePath(const FString& FileName)
{
	// Candidate paths cover (cross-platform via FPaths::Combine):
	//  - ProjectDir/..           -> <repo>/game_data/books/<FileName> (standard ue5_client/ layout)
	//  - ProjectContentDir/../.. -> ../../game_data/books/<FileName> (relative to Content/)
	//  - ProjectDir/../..        -> ../../game_data/books/<FileName>
	//  - ProjectContentDir/Data  -> packaged build fallback
	const TArray<FString> Candidates = {
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectDir(), TEXT(".."), TEXT("game_data"), TEXT("books"), FileName)),
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectContentDir(), TEXT(".."), TEXT(".."), TEXT("game_data"), TEXT("books"), FileName)),
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectDir(), TEXT(".."), TEXT(".."), TEXT("game_data"), TEXT("books"), FileName)),
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectContentDir(), TEXT("Data"), FileName))
	};

	for (const FString& Path : Candidates)
	{
		if (FPaths::FileExists(Path))
		{
			return Path;
		}
	}

	return Candidates[0];
}

FString UForgeLoreLibrary::ResolveDefaultLoreBooksPath()
{
	return ResolveLoreBookFilePath(TEXT("starter_lore_books.json"));
}

TArray<FString> UForgeLoreLibrary::ResolveDefaultLoreBookPaths()
{
	TArray<FString> Paths;
	Paths.Reserve(32);
	const FString StarterPath = ResolveLoreBookFilePath(TEXT("starter_lore_books.json"));
	Paths.Add(StarterPath);
	Paths.Add(ResolveLoreBookFilePath(TEXT("housing_thieves_books.json")));

	// Auto-discover individual volume_02/*.json (Books #29-#38) and volume_03/*.json (Books #39-#46)
	// Lore Books sorted alphabetically so all 46 multi-page Lore Books (500 pages total) load immediately.
	const FString BooksRootDir = FPaths::GetPath(StarterPath);
	const TCHAR* const VolumeSubdirs[] = {
		TEXT("volume_02"),
		TEXT("volume_03")
	};

	for (const TCHAR* const VolumeSubdir : VolumeSubdirs)
	{
		const FString VolumeDir = FPaths::Combine(BooksRootDir, VolumeSubdir);
		if (!FPaths::DirectoryExists(VolumeDir))
		{
			continue;
		}

		TArray<FString> FoundFiles;
		IFileManager::Get().FindFiles(FoundFiles, *FPaths::Combine(VolumeDir, TEXT("*.json")), true, false);
		FoundFiles.Sort();
		for (const FString& FileName : FoundFiles)
		{
			Paths.Add(FPaths::ConvertRelativePathToFull(FPaths::Combine(VolumeDir, FileName)));
		}
	}

	return Paths;
}

FString UForgeLoreLibrary::ResolvePathsAndCacheKey(const FString& CustomJsonPath, TArray<FString>& OutPaths)
{
	OutPaths.Reset();
	if (CustomJsonPath.IsEmpty())
	{
		OutPaths = ResolveDefaultLoreBookPaths();
		return FString::Join(OutPaths, TEXT("|"));
	}

	const FString ResolvedPath = FPaths::ConvertRelativePathToFull(CustomJsonPath);
	OutPaths.Add(ResolvedPath);
	return ResolvedPath;
}

TArray<FForgeLoreBook> UForgeLoreLibrary::LoadStarterBooks()
{
	TArray<FForgeLoreBook> Books;
	LoadAllLoreBooks(Books);
	return Books;
}

bool UForgeLoreLibrary::LoadAllLoreBooks(TArray<FForgeLoreBook>& OutBooks, FString CustomJsonPath)
{
	TArray<FString> PathsToLoad;
	const FString CacheKey = ResolvePathsAndCacheKey(CustomJsonPath, PathsToLoad);

	if (CachedBooks.Num() > 0 && CachedSourcePath == CacheKey)
	{
		OutBooks = CachedBooks;
		return true;
	}

	return ReloadLoreBooks(OutBooks, CustomJsonPath);
}

bool UForgeLoreLibrary::ReloadLoreBooks(TArray<FForgeLoreBook>& OutBooks, FString CustomJsonPath)
{
	TArray<FString> PathsToLoad;
	const FString CacheKey = ResolvePathsAndCacheKey(CustomJsonPath, PathsToLoad);

	OutBooks.Reset();
	TSet<FString> SeenBookIds;
	int32 LoadedFileCount = 0;
	int32 TotalPageCount = 0;

	for (const FString& FilePath : PathsToLoad)
	{
		TArray<FForgeLoreBook> FileBooks;
		if (!ParseLoreBooksFromFile(FilePath, FileBooks))
		{
			continue;
		}

		++LoadedFileCount;
		OutBooks.Reserve(OutBooks.Num() + FileBooks.Num());

		for (FForgeLoreBook& Book : FileBooks)
		{
			if (!Book.Id.IsEmpty())
			{
				const FString NormalizedId = Book.Id.ToLower();
				if (SeenBookIds.Contains(NormalizedId))
				{
					UE_LOG(LogForgeBridge, Verbose, TEXT("Skipping duplicate Lore Book id '%s' from %s"), *Book.Id, *FilePath);
					continue;
				}
				SeenBookIds.Add(NormalizedId);
			}

			TotalPageCount += Book.Pages.Num();
			OutBooks.Add(MoveTemp(Book));
		}
	}

	if (OutBooks.Num() == 0)
	{
		return false;
	}

	CachedBooks = OutBooks;
	CachedSourcePath = CacheKey;

	UE_LOG(
		LogForgeBridge,
		Log,
		TEXT("Loaded %d unique multi-page Lore Books (%d total pages) from %d file(s)."),
		OutBooks.Num(),
		TotalPageCount,
		LoadedFileCount);
	return true;
}

bool UForgeLoreLibrary::FindLoreBookById(const FString& BookId, FForgeLoreBook& OutBook, FString CustomJsonPath)
{
	TArray<FForgeLoreBook> Books;
	if (!LoadAllLoreBooks(Books, CustomJsonPath))
	{
		return false;
	}

	for (const FForgeLoreBook& Book : Books)
	{
		if (Book.Id.Equals(BookId, ESearchCase::IgnoreCase))
		{
			OutBook = Book;
			return true;
		}
	}

	return false;
}

TArray<FForgeLoreBook> UForgeLoreLibrary::FilterLoreBooksByRegion(const TArray<FForgeLoreBook>& AllBooks, const FString& RegionTag)
{
	if (RegionTag.IsEmpty())
	{
		return AllBooks;
	}

	TArray<FForgeLoreBook> Filtered;
	for (const FForgeLoreBook& Book : AllBooks)
	{
		if (Book.RegionTag.Contains(RegionTag, ESearchCase::IgnoreCase))
		{
			Filtered.Add(Book);
		}
	}
	return Filtered;
}

bool UForgeLoreLibrary::GetTwoPageSpread(
	const FForgeLoreBook& Book,
	int32 SpreadIndex,
	FString& OutLeftPage,
	FString& OutRightPage,
	int32& OutLeftPageNumber,
	int32& OutRightPageNumber,
	int32& OutTotalSpreads)
{
	OutLeftPage.Reset();
	OutRightPage.Reset();
	OutLeftPageNumber = 0;
	OutRightPageNumber = 0;

	const int32 TotalPages = Book.Pages.Num();
	if (TotalPages <= 0)
	{
		OutTotalSpreads = 0;
		return false;
	}

	OutTotalSpreads = (TotalPages + 1) / 2;
	const int32 ClampedSpread = FMath::Clamp(SpreadIndex, 0, OutTotalSpreads - 1);

	const int32 LeftIdx = ClampedSpread * 2;
	const int32 RightIdx = LeftIdx + 1;

	if (Book.Pages.IsValidIndex(LeftIdx))
	{
		OutLeftPage = Book.Pages[LeftIdx];
		OutLeftPageNumber = LeftIdx + 1;
	}

	if (Book.Pages.IsValidIndex(RightIdx))
	{
		OutRightPage = Book.Pages[RightIdx];
		OutRightPageNumber = RightIdx + 1;
	}

	return true;
}

void UForgeLoreLibrary::ClearCache()
{
	CachedBooks.Empty();
	CachedSourcePath.Empty();
}

bool UForgeLoreLibrary::ParseLoreBooksFromFile(const FString& FilePath, TArray<FForgeLoreBook>& OutBooks)
{
	if (!FPaths::FileExists(FilePath))
	{
		UE_LOG(LogForgeBridge, Warning, TEXT("Lore books JSON file not found at: %s"), *FilePath);
		return false;
	}

	FString JsonText;
	if (!FFileHelper::LoadFileToString(JsonText, *FilePath))
	{
		UE_LOG(LogForgeBridge, Error, TEXT("Failed to read Lore books JSON file: %s"), *FilePath);
		return false;
	}

	TSharedPtr<FJsonValue> RootValue;
	const TSharedRef<TJsonReader<>> Reader = TJsonReaderFactory<>::Create(JsonText);
	if (!FJsonSerializer::Deserialize(Reader, RootValue) || !RootValue.IsValid())
	{
		UE_LOG(LogForgeBridge, Error, TEXT("Failed to deserialize Lore Book JSON from: %s"), *FilePath);
		return false;
	}

	TArray<TSharedPtr<FJsonValue>> RootArray;
	if (RootValue->Type == EJson::Array)
	{
		RootArray = RootValue->AsArray();
	}
	else if (RootValue->Type == EJson::Object)
	{
		RootArray.Add(RootValue);
	}
	else
	{
		UE_LOG(LogForgeBridge, Error, TEXT("Unexpected Lore Book JSON root type in: %s"), *FilePath);
		return false;
	}

	OutBooks.Reserve(RootArray.Num());

	for (const TSharedPtr<FJsonValue>& EntryVal : RootArray)
	{
		if (!EntryVal.IsValid() || EntryVal->Type != EJson::Object)
		{
			continue;
		}

		const TSharedPtr<FJsonObject> BookObj = EntryVal->AsObject();
		if (!BookObj.IsValid())
		{
			continue;
		}

		FForgeLoreBook Book;
		BookObj->TryGetStringField(TEXT("id"), Book.Id);
		BookObj->TryGetStringField(TEXT("title"), Book.Title);
		BookObj->TryGetStringField(TEXT("author"), Book.Author);

		double EraNum = 0.0;
		if (BookObj->TryGetNumberField(TEXT("era_years_ago"), EraNum))
		{
			Book.EraYearsAgo = static_cast<int32>(EraNum);
		}

		BookObj->TryGetStringField(TEXT("region_tag"), Book.RegionTag);

		// `quest_clue_tag` is Option<String> in Rust (string or null).
		if (TSharedPtr<FJsonValue> ClueVal = BookObj->TryGetField(TEXT("quest_clue_tag")))
		{
			if (ClueVal->Type == EJson::String)
			{
				Book.QuestClueTag = ClueVal->AsString();
			}
		}

		const TArray<TSharedPtr<FJsonValue>>* PagesArray = nullptr;
		if (BookObj->TryGetArrayField(TEXT("pages"), PagesArray) && PagesArray)
		{
			Book.Pages.Reserve(PagesArray->Num());
			for (const TSharedPtr<FJsonValue>& PageVal : *PagesArray)
			{
				if (PageVal.IsValid() && PageVal->Type == EJson::String)
				{
					Book.Pages.Add(PageVal->AsString());
				}
			}
		}

		if (!Book.Id.IsEmpty() || !Book.Title.IsEmpty())
		{
			OutBooks.Add(MoveTemp(Book));
		}
	}

	return OutBooks.Num() > 0;
}
