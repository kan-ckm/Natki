# sourced by the other scripts, finds the java and gradle this project builds with

jdk="${NATKI_JAVA_HOME:-$HOME/.local/opt/jdk-17}"
[ -x "$jdk/bin/java" ] && export JAVA_HOME="$jdk"

run_gradle() {
  local gradle="$HOME/.gradle/natki-gradle/gradle-8.11.1/bin/gradle"
  [ -x "$gradle" ] || gradle="$(command -v gradle)" || { echo "Gradle not found. Install Gradle 8.11.1 first." >&2; return 1; }
  "$gradle" --no-daemon --console=plain "$@"
}
