// Copyright Veldris Open Forge. MIT License.

#include "ForgeLoreLibrary.h"
#include "ForgeBridgeModule.h"

#include "Dom/JsonObject.h"
#include "Dom/JsonValue.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"

TArray<FForgeLoreBook> UForgeLoreLibrary::CachedBooks;
FString UForgeLoreLibrary::CachedSourcePath;

FString UForgeLoreLibrary::ResolveDefaultLoreBooksPath()
{
	// Candidate paths cover:
	//  - ProjectDir/..          -> <repo>/game_data/books/starter_lore_books.json (standard ue5_client/ layout)
	//  - ProjectContentDir/../.. -> ../../game_data/books/starter_lore_books.json (relative to Content/)
	//  - ProjectDir/../..       -> ../../game_data/books/starter_lore_books.json
	//  - ProjectContentDir/Data -> packaged build fallback
	const TArray<FString> Candidates = {
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectDir(), TEXT(".."), TEXT("game_data"), TEXT("books"), TEXT("starter_lore_books.json"))),
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectContentDir(), TEXT(".."), TEXT(".."), TEXT("game_data"), TEXT("books"), TEXT("starter_lore_books.json"))),
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectDir(), TEXT(".."), TEXT(".."), TEXT("game_data"), TEXT("books"), TEXT("starter_lore_books.json"))),
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectContentDir(), TEXT("Data"), TEXT("starter_lore_books.json")))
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

bool UForgeLoreLibrary::LoadAllLoreBooks(TArray<FForgeLoreBook>& OutBooks, FString CustomJsonPath)
{
	const FString ResolvedPath = CustomJsonPath.IsEmpty()
		? ResolveDefaultLoreBooksPath()
		: FPaths::ConvertRelativePathToFull(CustomJsonPath);

	if (CachedBooks.Num() > 0 && CachedSourcePath == ResolvedPath)
	{
		OutBooks = CachedBooks;
		return true;
	}

	return ReloadLoreBooks(OutBooks, ResolvedPath);
}

bool UForgeLoreLibrary::ReloadLoreBooks(TArray<FForgeLoreBook>& OutBooks, FString CustomJsonPath)
{
	const FString ResolvedPath = CustomJsonPath.IsEmpty()
		? ResolveDefaultLoreBooksPath()
		: FPaths::ConvertRelativePathToFull(CustomJsonPath);

	OutBooks.Reset();
	if (!ParseLoreBooksFromFile(ResolvedPath, OutBooks))
	{
		return false;
	}

	CachedBooks = OutBooks;
	CachedSourcePath = ResolvedPath;

	UE_LOG(LogForgeBridge, Log, TEXT("Loaded %d multi-page Lore Books from %s"), OutBooks.Num(), *ResolvedPath);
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

	TArray<TSharedPtr<FJsonValue>> RootArray;
	const TSharedRef<TJsonReader<>> Reader = TJsonReaderFactory<>::Create(JsonText);
	if (!FJsonSerializer::Deserialize(Reader, RootArray))
	{
		UE_LOG(LogForgeBridge, Error, TEXT("Failed to deserialize JSON array from: %s"), *FilePath);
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
