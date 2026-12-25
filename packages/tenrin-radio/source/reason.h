// Why a station didn't play, in plain words, from what its server answered
// when Radio asked it again (Radio::explain). The player's own reasons are
// written for programmers ("Could not open file" for a page that isn't there).
#pragma once

#include <QString>

// httpStatus: the server's answer (0 if none came); networkError: the
// QNetworkReply::NetworkError the request ended with. Empty when the server
// answered normally, so the reason lies with the stream itself.
QString plainReason(int httpStatus, int networkError);
