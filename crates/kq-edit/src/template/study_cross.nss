void main() {
    if (!GetGlobalBoolean("STUDY_GATE")) {
        SetGlobalBoolean("STUDY_GATE", 1);
        if (GetGlobalBoolean("STUDY_GATE")) {
            PrintString("Study threshold crossed for the first time.");
        }
    } else {
        PrintString("Study threshold crossed again.");
    }
}
